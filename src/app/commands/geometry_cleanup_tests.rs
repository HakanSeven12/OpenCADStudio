use crate::app::{Message, OpenCADStudio};
use crate::modules::manage::geometry_cleanup_settings::{CleanupSettings, SAMPLE_GCS};
use crate::ui::dock::PanelId;
use crate::ui::window::geometry_cleanup::{ErrorType, Finding, Fix, GeometryCleanupMsg};
use document::entities::{Arc, Line, LwPolyline};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use ocs_geom::geom2d::cleanup::AngleErrorKind::{self, Absolute, Relative};
use ocs_geom::geom2d::cleanup::EndErrorKind;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::TabMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::HistoryMsg;
use crate::ui::messages::BackgroundMsg;

fn app() -> (OpenCADStudio, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    (app, i)
}

fn add(app: &mut OpenCADStudio, entity: EntityType) -> Handle {
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(entity)
}

fn line(app: &mut OpenCADStudio, a: [f64; 2], b: [f64; 2]) -> Handle {
    add(
        app,
        EntityType::Line(Line::from_points(
            Vector3::new(a[0], a[1], 0.0),
            Vector3::new(b[0], b[1], 0.0),
        )),
    )
}

fn ends(app: &OpenCADStudio, handle: Handle) -> [[f64; 2]; 2] {
    match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
        Some(EntityType::Line(line)) => [[line.start.x, line.start.y], [line.end.x, line.end.y]],
        other => panic!("expected a line, found {other:?}"),
    }
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9
}

/// Scan `objects` as Select Objects does.
fn scan(app: &mut OpenCADStudio, objects: &[Handle]) -> Vec<Finding> {
    let list: Vec<String> = objects.iter().map(|h| format!("{:X}", h.value())).collect();
    let _ = app.dispatch_command(&format!("_GEOMETRYCLEANUPSCAN {}", list.join(",")));
    findings(app)
}

fn findings(app: &OpenCADStudio) -> Vec<Finding> {
    app.palettes.geometry_cleanup
        .scan
        .as_ref()
        .map(|scan| scan.findings.clone())
        .unwrap_or_default()
}

fn fix(app: &mut OpenCADStudio, kind: impl Into<ErrorType>, fix: Fix) {
    let kind = kind.into();
    let index = findings(app)
        .iter()
        .position(|finding| finding.kind == kind)
        .expect("the error is listed");
    let _ = app.update(Message::GeometryCleanup(GeometryCleanupMsg::Fix(
        index, fix,
    )));
}

/// A wall (x = 10), a line 0.4 past it, a line 0.3 short of it, and two
/// lines whose ends are 0.2 apart. The mean length is 51.98, so the
/// proposed tolerance (1% of it) is 0.5198.
fn errors_drawing(app: &mut OpenCADStudio) -> [Handle; 5] {
    let wall = line(app, [10.0, -100.0], [10.0, 100.0]);
    let over = line(app, [0.0, 50.0], [10.4, 50.0]);
    let under = line(app, [0.0, -50.0], [9.7, -50.0]);
    let left = line(app, [-60.0, 0.0], [-40.0, 0.0]);
    let right = line(app, [-39.8, 0.0], [-20.0, 0.0]);
    [wall, over, under, left, right]
}

#[test]
fn open_and_close_show_and_hide_the_palette() {
    let (mut app, _) = app();
    let _ = app.dispatch_command("GEOMETRYCLEANUPOPEN");
    assert!(app.palettes.geometry_cleanup.show);
    assert!(app.dock_panel_wanted(PanelId::GeometryCleanup));
    let _ = app.dispatch_command("GEOMETRYCLEANUPCLOSE");
    assert!(!app.palettes.geometry_cleanup.show);
}

#[test]
fn a_scan_lists_each_end_error_of_the_selection() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    let [_, over, under, left, right] = objects;
    let found = scan(&mut app, &objects);
    let tolerance = app
        .palettes.geometry_cleanup
        .scan
        .as_ref()
        .unwrap()
        .tolerances
        .gap
        .unwrap();
    assert!(tolerance > 0.4, "proposed tolerance {tolerance}");
    let mut kinds: Vec<(ErrorType, Handle)> = found.iter().map(|f| (f.kind, f.handle)).collect();
    kinds.sort_by_key(|(kind, handle)| (*kind, handle.value()));
    assert_eq!(
        kinds,
        [
            (ErrorType::Gap, left),
            (ErrorType::Overshoot, over),
            (ErrorType::Undershoot, under),
        ]
    );
    let gap = found.iter().find(|f| f.kind == ErrorType::Gap).unwrap();
    assert_eq!(gap.other, Some((right, true)));
}

#[test]
fn trim_cuts_an_overshoot_back_as_one_undo_step() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    fix(&mut app, EndErrorKind::Overshoot, Fix::Trim);
    assert!(near(ends(&app, objects[1])[1], [10.0, 50.0]));
    assert!(
        !findings(&app)
            .iter()
            .any(|f| f.kind == ErrorType::Overshoot),
        "the list is scanned again after the fix"
    );
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert!(near(ends(&app, objects[1])[1], [10.4, 50.0]));
}

#[test]
fn extend_runs_an_undershoot_on_to_the_wall() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    fix(&mut app, EndErrorKind::Undershoot, Fix::Extend);
    assert!(near(ends(&app, objects[2])[1], [10.0, -50.0]));
}

#[test]
fn stretch_and_move_close_a_gap() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    fix(&mut app, EndErrorKind::Gap, Fix::Stretch);
    assert_eq!(ends(&app, objects[3]), [[-60.0, 0.0], [-39.8, 0.0]]);

    let (mut app, _) = self::app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    fix(&mut app, EndErrorKind::Gap, Fix::Move);
    let moved = ends(&app, objects[3]);
    assert!(near(moved[0], [-59.8, 0.0]) && near(moved[1], [-39.8, 0.0]));
}

#[test]
fn extend_takes_both_ends_of_a_corner_gap_to_the_corner() {
    let (mut app, _) = app();
    let wide = line(&mut app, [-200.0, -200.0], [200.0, 200.0]);
    let a = line(&mut app, [0.0, 0.0], [10.0, 0.0]);
    let b = line(&mut app, [10.2, 0.1], [10.2, 10.0]);
    let found = scan(&mut app, &[wide, a, b]);
    let gap = found.iter().find(|f| f.kind == ErrorType::Gap).copied();
    let gap = gap.expect("a gap");
    assert!(gap.fixes().contains(&Fix::ExtendBoth));
    fix(&mut app, EndErrorKind::Gap, Fix::ExtendBoth);
    assert!(near(ends(&app, a)[1], [10.2, 0.0]));
    assert!(near(ends(&app, b)[0], [10.2, 0.0]));
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert!(near(ends(&app, a)[1], [10.0, 0.0]), "one undo step");
    assert!(near(ends(&app, b)[0], [10.2, 0.1]), "one undo step");
}

#[test]
fn an_arc_end_is_trimmed_along_its_circle() {
    let (mut app, i) = app();
    let wall = line(&mut app, [0.0, -100.0], [0.0, 100.0]);
    // A quarter arc about (10, 5) whose end runs 0.02 rad past the wall.
    let arc = add(
        &mut app,
        EntityType::Arc(Arc::from_center_radius_angles(
            Vector3::new(10.0, 5.0, 0.0),
            10.0,
            std::f64::consts::FRAC_PI_2,
            std::f64::consts::PI + 0.02,
        )),
    );
    let found = scan(&mut app, &[wall, arc]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, ErrorType::Overshoot);
    fix(&mut app, EndErrorKind::Overshoot, Fix::Trim);
    match app.tabs[i].scene.session.document.get_entity(arc) {
        Some(EntityType::Arc(arc)) => {
            let end = std::f64::consts::PI;
            assert!((arc.end_angle.rem_euclid(std::f64::consts::TAU) - end).abs() < 1e-9);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_polyline_arc_end_keeps_its_circle_when_extended() {
    let (mut app, i) = app();
    let wall = line(&mut app, [-100.0, 10.0], [100.0, 10.0]);
    // From (20, 0) a straight segment to (10, 0), then an arc of radius 10
    // about (10, 10) that stops 0.03 rad short of the top wall.
    let stop = -std::f64::consts::FRAC_PI_2 - (std::f64::consts::FRAC_PI_2 - 0.03);
    let end = [10.0 + 10.0 * stop.cos(), 10.0 + 10.0 * stop.sin()];
    let mut polyline = LwPolyline::from_points(vec![
        Vector2::new(20.0, 0.0),
        Vector2::new(10.0, 0.0),
        Vector2::new(end[0], end[1]),
    ]);
    // Clockwise from -90° to `stop`.
    let sweep = stop + std::f64::consts::FRAC_PI_2;
    polyline.vertices[1].bulge = (sweep / 4.0).tan();
    let handle = add(&mut app, EntityType::LwPolyline(polyline));
    let found = scan(&mut app, &[wall, handle]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, ErrorType::Undershoot);
    assert!(near(found[0].target, [0.0, 10.0]), "{found:?}");
    fix(&mut app, EndErrorKind::Undershoot, Fix::Extend);
    match app.tabs[i].scene.session.document.get_entity(handle) {
        Some(EntityType::LwPolyline(polyline)) => {
            let last = polyline.vertices[2].location;
            assert!(near([last.x, last.y], [0.0, 10.0]));
            let quarter = (-std::f64::consts::FRAC_PI_2 / 4.0).tan();
            assert!((polyline.vertices[1].bulge - quarter).abs() < 1e-9);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn locked_layers_and_lines_off_the_xy_plane_are_not_scanned() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    {
        let document = &mut app.tabs[i].scene.session.document;
        let mut layer = document::tables::Layer::new("Locked");
        layer.handle = document.allocate_handle();
        layer.flags.locked = true;
        document.layers.add(layer).unwrap();
        document
            .get_entity_mut(objects[1])
            .unwrap()
            .common_mut()
            .layer = "Locked".into();
        if let Some(EntityType::Line(line)) = document.get_entity_mut(objects[2]) {
            line.end.z = 1.0;
        }
    }
    let kinds: Vec<ErrorType> = scan(&mut app, &objects).iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [ErrorType::Gap]);
}

#[test]
fn a_fix_after_the_drawing_changed_changes_nothing() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    // The overshooting line is moved away after the scan.
    shift(&mut app, objects[1], -50.0);
    let before = ends(&app, objects[1]);
    let undo = app.tabs[i].history.undo_stack.len();
    fix(&mut app, EndErrorKind::Overshoot, Fix::Trim);
    assert_eq!(ends(&app, objects[1]), before);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
}

#[test]
fn select_objects_scans_what_the_user_selects() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    let _ = app.update(Message::GeometryCleanup(GeometryCleanupMsg::SelectObjects));
    let cmd = app.tabs[i].active_cmd.as_ref().expect("a selection prompt");
    assert_eq!(cmd.name(), "GEOMETRYCLEANUPOPEN");
    assert!(cmd.selection_gathering().map_or(false, |cap| cap.is_selection_gathering()));
    let result = app.tabs[i]
        .active_cmd
        .as_mut()
        .unwrap()
        .selection_gathering_mut().map_or(crate::command::CmdResult::Cancel, |cap| cap.on_selection_complete(objects.to_vec()));
    let _ = app.apply_cmd_result(result);
    assert_eq!(findings(&app).len(), 3);
    assert!(app.tabs[i].scene.session.selection_set.selected.is_empty());
}

#[test]
fn picking_an_error_selects_its_objects() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    let found = scan(&mut app, &objects);
    let gap = found.iter().position(|f| f.kind == ErrorType::Gap).unwrap();
    let _ = app.update(Message::GeometryCleanup(GeometryCleanupMsg::Pick(gap)));
    assert_eq!(app.palettes.geometry_cleanup.picked, Some(gap));
    let selected = &app.tabs[i].scene.session.selection_set.selected;
    assert!(selected.contains(&objects[3]) && selected.contains(&objects[4]));
    assert_eq!(selected.len(), 2);
}

/// Open the palette and scan `objects` in it.
fn open_and_scan(app: &mut OpenCADStudio, objects: &[Handle]) {
    let _ = app.dispatch_command("GEOMETRYCLEANUPOPEN");
    scan(app, objects);
}

/// Move a line by hand, outside the palette.
fn shift(app: &mut OpenCADStudio, handle: Handle, dx: f64) {
    let i = app.active_tab;
    if let Some(EntityType::Line(line)) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
        line.start.x += dx;
        line.end.x += dx;
    }
    app.tabs[i]
        .scene
        .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
}

#[test]
fn the_open_palette_lists_an_error_again_after_its_repair_is_undone() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    fix(&mut app, EndErrorKind::Overshoot, Fix::Trim);
    assert!(!findings(&app)
        .iter()
        .any(|f| f.kind == ErrorType::Overshoot));
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert!(findings(&app)
        .iter()
        .any(|f| f.kind == ErrorType::Overshoot));
}

#[test]
fn the_open_palette_scans_again_after_an_edit_and_keeps_the_picked_error() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let gap = findings(&app)
        .iter()
        .position(|f| f.kind == ErrorType::Gap)
        .unwrap();
    let _ = app.update(Message::GeometryCleanup(GeometryCleanupMsg::Pick(gap)));
    let picked = findings(&app)[gap];
    // The overshooting line is moved away from the wall.
    shift(&mut app, objects[1], -50.0);
    app.refresh_geometry_cleanup_if_stale();
    let now = findings(&app);
    assert!(
        !now.iter().any(|f| f.kind == ErrorType::Overshoot),
        "{now:?}"
    );
    let index = app.palettes.geometry_cleanup.picked.expect("still picked");
    assert!(now[index].same_error(&picked));
}

#[test]
fn the_palette_waits_for_a_running_command_before_it_scans_again() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let before = findings(&app);
    let _ = app.update(Message::GeometryCleanup(GeometryCleanupMsg::SelectObjects));
    assert!(app.tabs[i].active_cmd.is_some());
    shift(&mut app, objects[1], -50.0);
    app.refresh_geometry_cleanup_if_stale();
    assert_eq!(findings(&app), before, "no scan while the command runs");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(app.tabs[i].active_cmd.is_none());
    assert_ne!(findings(&app), before, "the scan comes when it ends");
}

#[test]
fn a_closed_palette_does_not_scan_again() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    let before = findings(&app);
    shift(&mut app, objects[1], -50.0);
    app.refresh_geometry_cleanup_if_stale();
    assert_eq!(findings(&app), before);
}

fn picked(app: &OpenCADStudio) -> Option<Finding> {
    app.palettes.geometry_cleanup
        .picked
        .map(|index| findings(app)[index])
}

fn selected(app: &OpenCADStudio) -> Vec<Handle> {
    let mut handles: Vec<Handle> = app.tabs[app.active_tab]
        .scene
        .session.selection_set.selected
        .iter()
        .copied()
        .collect();
    handles.sort_by_key(|handle| handle.value());
    handles
}

/// The rows are Gap, Overshoot, Undershoot. A repair picks the next row,
/// or the row above it at the end, and selects its objects.
#[test]
fn a_repair_picks_the_next_row() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    let [_, _, under, left, right] = objects;
    open_and_scan(&mut app, &objects);
    fix(&mut app, EndErrorKind::Overshoot, Fix::Trim);
    assert_eq!(picked(&app).map(|f| f.kind), Some(ErrorType::Undershoot));
    assert_eq!(selected(&app), [under]);
    fix(&mut app, EndErrorKind::Undershoot, Fix::Extend);
    assert_eq!(picked(&app).map(|f| f.kind), Some(ErrorType::Gap));
    assert_eq!(selected(&app), [left, right]);
    fix(&mut app, EndErrorKind::Gap, Fix::Stretch);
    assert_eq!(picked(&app), None, "no error is left");
}

#[test]
fn a_folded_type_is_skipped_by_the_next_pick() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let _ = app.update(Message::GeometryCleanup(GeometryCleanupMsg::Fold(
        ErrorType::Undershoot,
    )));
    fix(&mut app, EndErrorKind::Overshoot, Fix::Trim);
    assert_eq!(picked(&app).map(|f| f.kind), Some(ErrorType::Gap));
}

#[test]
fn a_repair_that_fails_keeps_the_pick() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let gap = findings(&app)
        .iter()
        .position(|f| f.kind == ErrorType::Gap)
        .unwrap();
    let _ = app.update(Message::GeometryCleanup(GeometryCleanupMsg::Pick(gap)));
    // The overshoot is gone before its repair is pressed; the list is not
    // scanned again in between, as in a palette that waits for a command.
    let i = app.active_tab;
    if let Some(EntityType::Line(line)) = app.tabs[i].scene.session.document.get_entity_mut(objects[1]) {
        line.end.x = 10.0;
    }
    app.tabs[i]
        .scene
        .bump_entities(&[(objects[1], crate::scene::ChangeKind::Modified)]);
    fix(&mut app, EndErrorKind::Overshoot, Fix::Trim);
    assert_eq!(picked(&app).map(|f| f.kind), Some(ErrorType::Gap));
}

#[test]
fn opening_the_palette_scans_the_selected_objects_only_when_there_are_some() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    let _ = app.dispatch_command("GEOMETRYCLEANUPOPEN");
    assert!(app.palettes.geometry_cleanup.scan.is_none(), "nothing was selected");
    for &handle in &objects {
        app.tabs[i].scene.select_entity(handle, false);
    }
    let _ = app.dispatch_command("GEOMETRYCLEANUPOPEN");
    assert_eq!(findings(&app).len(), 3);
}

#[test]
fn folding_a_type_again_unfolds_it() {
    let (mut app, _) = app();
    let fold = |app: &mut OpenCADStudio| {
        let _ = app.update(Message::GeometryCleanup(GeometryCleanupMsg::Fold(
            ErrorType::Gap,
        )));
    };
    fold(&mut app);
    assert_eq!(app.palettes.geometry_cleanup.folded, [ErrorType::Gap]);
    fold(&mut app);
    assert!(app.palettes.geometry_cleanup.folded.is_empty());
}

#[test]
fn move_takes_the_whole_object_across_a_gap_in_x_and_y() {
    let (mut app, _) = app();
    let a = line(&mut app, [-40.0, 5.0], [10.0, 5.0]);
    let b = line(&mut app, [10.2, 5.1], [60.0, 5.1]);
    let kinds: Vec<ErrorType> = scan(&mut app, &[a, b]).iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [ErrorType::Gap]);
    fix(&mut app, EndErrorKind::Gap, Fix::Move);
    let moved = ends(&app, a);
    assert!(
        near(moved[0], [-39.8, 5.1]) && near(moved[1], [10.2, 5.1]),
        "{moved:?}"
    );
}

#[test]
fn a_repair_that_the_error_does_not_offer_changes_nothing() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    let undo = app.tabs[i].history.undo_stack.len();
    fix(&mut app, EndErrorKind::Gap, Fix::Trim);
    assert_eq!(ends(&app, objects[3]), [[-60.0, 0.0], [-40.0, 0.0]]);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
}

#[test]
fn arcs_and_polylines_off_the_world_xy_plane_are_not_read() {
    use crate::modules::manage::geometry_cleanup::cleanup_curve;
    let arc = Arc::from_center_radius_angles(Vector3::new(1.0, 2.0, 0.0), 5.0, 0.0, 1.0);
    let polyline = LwPolyline::from_points(vec![Vector2::new(0.0, 0.0), Vector2::new(5.0, 0.0)]);
    assert!(cleanup_curve(&EntityType::Arc(arc.clone())).is_some());
    assert!(cleanup_curve(&EntityType::LwPolyline(polyline.clone())).is_some());
    for normal in [
        Vector3::new(0.0, 0.0, -1.0),
        Vector3::new(0.6, 0.0, 0.8),
        Vector3::new(0.0, 0.6, 0.8),
    ] {
        let mut tilted = arc.clone();
        tilted.normal = normal;
        assert!(
            cleanup_curve(&EntityType::Arc(tilted)).is_none(),
            "{normal:?}"
        );
        let mut tilted = polyline.clone();
        tilted.normal = normal;
        assert!(
            cleanup_curve(&EntityType::LwPolyline(tilted)).is_none(),
            "{normal:?}"
        );
    }
    let mut raised = arc;
    raised.center.z = 1.0;
    assert!(cleanup_curve(&EntityType::Arc(raised)).is_none());
    let mut raised = polyline;
    raised.elevation = 1.0;
    assert!(cleanup_curve(&EntityType::LwPolyline(raised)).is_none());
}

#[test]
fn a_two_point_polyline_is_extended_at_its_end() {
    let (mut app, i) = app();
    let wall = line(&mut app, [10.0, -100.0], [10.0, 100.0]);
    let handle = add(
        &mut app,
        EntityType::LwPolyline(LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(9.7, 0.0),
        ])),
    );
    let kinds: Vec<ErrorType> = scan(&mut app, &[wall, handle])
        .iter()
        .map(|f| f.kind)
        .collect();
    assert_eq!(kinds, [ErrorType::Undershoot]);
    fix(&mut app, EndErrorKind::Undershoot, Fix::Extend);
    match app.tabs[i].scene.session.document.get_entity(handle) {
        Some(EntityType::LwPolyline(polyline)) => {
            let last = polyline.vertices[1].location;
            assert!(near([last.x, last.y], [10.0, 0.0]), "{last:?}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn stretch_moves_the_grip_at_the_end_that_it_repairs() {
    use crate::modules::manage::geometry_cleanup::stretched;
    for (start, end, to) in [
        ([10.0, 5.0], [20.0, 5.0], [25.0, 5.0]),
        ([5.0, 10.0], [5.0, 20.0], [5.0, 25.0]),
    ] {
        let entity = EntityType::Line(Line::from_points(
            Vector3::new(start[0], start[1], 0.0),
            Vector3::new(end[0], end[1], 0.0),
        ));
        match stretched(&entity, false, to) {
            Some(EntityType::Line(line)) => {
                assert!(near([line.start.x, line.start.y], start), "{line:?}");
                assert!(near([line.end.x, line.end.y], to), "{line:?}");
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn the_same_error_is_the_same_type_at_the_same_end_of_the_same_object() {
    let error = Finding {
        kind: ErrorType::Gap,
        handle: Handle::new(1),
        at_start: true,
        location: [0.0, 0.0],
        target: [0.1, 0.0],
        other: None,
        corner: None,
        deviation: 0.1,
        angle: None,
        stretch: true,
    };
    let moved = Finding {
        location: [1.0, 1.0],
        deviation: 0.2,
        ..error
    };
    assert!(error.same_error(&moved));
    for other in [
        Finding {
            kind: ErrorType::Overshoot,
            ..error
        },
        Finding {
            handle: Handle::new(2),
            ..error
        },
        Finding {
            at_start: false,
            ..error
        },
    ] {
        assert!(!error.same_error(&other), "{other:?}");
    }
}

#[test]
fn two_relative_angles_of_one_line_are_two_errors() {
    let error = Finding {
        kind: ErrorType::RelativeAngle,
        handle: Handle::new(1),
        at_start: false,
        location: [2.3, 1.7],
        target: [2.3, 1.7],
        other: Some((Handle::new(2), false)),
        corner: None,
        deviation: 1.5,
        angle: None,
        stretch: false,
    };
    let moved = Finding {
        location: [4.1, 2.9],
        ..error
    };
    assert!(error.same_error(&moved));
    let other_line = Finding {
        other: Some((Handle::new(3), false)),
        ..error
    };
    assert!(!error.same_error(&other_line));
}

#[test]
fn the_settings_are_kept_in_the_user_profile() {
    let (mut app, _) = app();
    app.palettes.geometry_cleanup.settings = Some(CleanupSettings::proposed(0.4));
    let json = serde_json::to_string(&app.current_config()).unwrap();
    let loaded: crate::app::config::AppConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(
        loaded.geometry_cleanup,
        Some(CleanupSettings::proposed(0.4))
    );
    let (mut other, _) = self::app();
    other.apply_config(loaded);
    assert_eq!(
        other.palettes.geometry_cleanup.settings,
        Some(CleanupSettings::proposed(0.4))
    );
}

#[test]
fn a_profile_from_before_the_settings_has_none() {
    let loaded: crate::app::config::AppConfig = serde_json::from_str("{}").unwrap();
    assert_eq!(loaded.geometry_cleanup, None);
}

#[test]
fn a_scan_uses_the_saved_tolerance_of_each_type() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    let mut settings = CleanupSettings::proposed(0.5198);
    settings.set(EndErrorKind::Undershoot, None);
    settings.set(EndErrorKind::Gap, Some(0.1));
    app.palettes.geometry_cleanup.settings = Some(settings);
    let kinds: Vec<ErrorType> = scan(&mut app, &objects).iter().map(|f| f.kind).collect();
    assert_eq!(kinds, [ErrorType::Overshoot]);
}

#[test]
fn without_saved_settings_each_type_uses_the_proposed_tolerance() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    let tolerances = app.palettes.geometry_cleanup.scan.as_ref().unwrap().tolerances;
    assert!(
        (tolerances.gap.unwrap() - 0.5198).abs() < 1e-9,
        "{tolerances:?}"
    );
    assert_eq!(tolerances.gap, tolerances.overshoot);
    assert_eq!(tolerances.gap, tolerances.undershoot);
}

fn settings_msg(app: &mut OpenCADStudio, m: GeometryCleanupMsg) {
    let _ = app.update(Message::GeometryCleanup(m));
}

/// A folder of its own for each test that writes files.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ocs-gcs-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn shown_kinds(app: &OpenCADStudio) -> Vec<EndErrorKind> {
    let dialog = app.palettes.geometry_cleanup.dialog.as_ref().expect("the dialog");
    dialog.rows.iter().map(|(kind, _)| *kind).collect()
}

#[test]
fn the_settings_dialog_opens_with_the_proposed_tolerances() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    assert_eq!(
        app.active_modal,
        Some(crate::app::ModalKind::GeometryCleanupSettings)
    );
    let dialog = app.palettes.geometry_cleanup.dialog.as_ref().expect("the dialog");
    assert_eq!(dialog.rows.len(), 3);
    assert!((dialog.proposed.expect("proposed at once") - 0.5198).abs() < 1e-9);
    assert_eq!(
        dialog.parsed(),
        Some(CleanupSettings::proposed(0.5198)),
        "the boxes hold the proposed tolerance"
    );
}

#[test]
fn scan_saves_the_settings_and_scans_the_drawing() {
    // No scan before: Scan scans all of model space.
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsRemove(EndErrorKind::Undershoot),
    );
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    assert!(app.palettes.geometry_cleanup.dialog.is_none() && app.active_modal.is_none());
    assert!(app.palettes.geometry_cleanup.show, "the palette shows the result");
    let saved = app.palettes.geometry_cleanup.settings.as_ref().expect("saved");
    assert_eq!(saved.tolerance(EndErrorKind::Undershoot), None);
    let mut kinds: Vec<ErrorType> = findings(&app).iter().map(|f| f.kind).collect();
    kinds.sort();
    assert_eq!(kinds, [ErrorType::Gap, ErrorType::Overshoot]);
}

#[test]
fn scan_rescans_the_objects_of_the_last_scan() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    // A line 0.2 short of a second wall, not in the first scan.
    let extra = line(&mut app, [100.0, 0.0], [109.8, 0.0]);
    let _wall = line(&mut app, [110.0, -100.0], [110.0, 100.0]);
    scan(&mut app, &objects);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    assert!(
        !findings(&app).iter().any(|f| f.handle == extra),
        "only the objects of the last scan"
    );
    assert_eq!(findings(&app).len(), 3);
}

#[test]
fn scan_waits_for_tolerances_that_are_numbers() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, "abc".into()),
    );
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    assert!(app.palettes.geometry_cleanup.dialog.is_some());
    assert!(app.palettes.geometry_cleanup.settings.is_none());
}

#[test]
fn cancel_changes_nothing() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsRemove(EndErrorKind::Gap),
    );
    settings_msg(&mut app, GeometryCleanupMsg::SettingsCancel);
    assert!(app.palettes.geometry_cleanup.dialog.is_none() && app.active_modal.is_none());
    assert!(app.palettes.geometry_cleanup.settings.is_none());
    assert!(app.palettes.geometry_cleanup.scan.is_none());
}

#[test]
fn the_proposed_tolerance_is_put_in_the_box_and_a_removed_type_can_be_added_back() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, "1".into()),
    );
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsUseProposed(EndErrorKind::Gap),
    );
    let gap = |app: &OpenCADStudio| {
        let dialog = app.palettes.geometry_cleanup.dialog.as_ref().unwrap();
        dialog.parsed().unwrap().tolerance(EndErrorKind::Gap)
    };
    assert_eq!(gap(&app), Some(0.5198));
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsRemove(EndErrorKind::Overshoot),
    );
    assert_eq!(
        app.palettes.geometry_cleanup.dialog.as_ref().unwrap().removed(),
        [EndErrorKind::Overshoot]
    );
    assert_eq!(
        shown_kinds(&app),
        [EndErrorKind::Gap, EndErrorKind::Undershoot]
    );
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsAdd(EndErrorKind::Overshoot),
    );
    assert_eq!(
        shown_kinds(&app),
        [
            EndErrorKind::Gap,
            EndErrorKind::Overshoot,
            EndErrorKind::Undershoot
        ]
    );
    let dialog = app.palettes.geometry_cleanup.dialog.as_ref().unwrap();
    assert_eq!(
        dialog.parsed().unwrap().tolerance(EndErrorKind::Overshoot),
        Some(0.5198)
    );
}

#[test]
fn import_reads_a_full_file_and_export_writes_its_angle_rows_back() {
    let dir = scratch("import-export");
    let source = dir.join("test.gcs");
    std::fs::write(&source, SAMPLE_GCS).unwrap();
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsImported(source.clone()),
    );
    let dialog = app.palettes.geometry_cleanup.dialog.as_ref().unwrap();
    assert_eq!(dialog.rows[0].1, "0.4");
    let angles = dialog.opened.angle_tolerances();
    assert_eq!(angles.absolute.len() + angles.relative.len(), 4);
    assert_eq!(
        dialog.file.as_deref(),
        Some(source.display().to_string().as_str())
    );
    let target = dir.join("out.gcs");
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsExportTo(target.clone()),
    );
    let written = std::fs::read_to_string(&target).unwrap();
    assert_eq!(
        CleanupSettings::parse_gcs(&written).unwrap(),
        CleanupSettings::parse_gcs(SAMPLE_GCS).unwrap()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_that_cannot_be_read_changes_nothing() {
    let dir = scratch("unreadable");
    let broken = dir.join("broken.gcs");
    std::fs::write(&broken, "not json").unwrap();
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    let before = app.palettes.geometry_cleanup.dialog.as_ref().unwrap().parsed();
    for path in [dir.join("missing.gcs"), broken] {
        let errors = app.command_line.history.len();
        settings_msg(&mut app, GeometryCleanupMsg::SettingsImported(path));
        assert_eq!(
            app.palettes.geometry_cleanup.dialog.as_ref().unwrap().parsed(),
            before
        );
        assert!(app.command_line.history.len() > errors, "an error is shown");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn scan_with_no_types_finds_nothing() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    for kind in [
        EndErrorKind::Gap,
        EndErrorKind::Overshoot,
        EndErrorKind::Undershoot,
    ] {
        settings_msg(&mut app, GeometryCleanupMsg::SettingsRemove(kind));
    }
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    assert!(app.palettes.geometry_cleanup.scan.is_some());
    assert!(findings(&app).is_empty());
}

#[test]
fn scan_from_another_tab_scans_the_current_drawing() {
    let (mut app, _) = app();
    let first = errors_drawing(&mut app);
    scan(&mut app, &first[..1]);
    app.push_test_document();
    app.active_tab = app.tabs.len() - 1;
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    let scan = app.palettes.geometry_cleanup.scan.as_ref().unwrap();
    assert_eq!(scan.tab, app.tabs[i].id);
    assert_eq!(scan.findings.len(), 3);
}

#[test]
fn a_tolerance_too_large_to_keep_disables_scan() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, "1e303".into()),
    );
    assert_eq!(app.palettes.geometry_cleanup.dialog.as_ref().unwrap().parsed(), None);
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    assert!(app.palettes.geometry_cleanup.settings.is_none());
}

#[test]
fn a_profile_with_settings_that_cannot_be_read_keeps_the_rest() {
    let json = r#"{"show_command_history": true,
        "geometry_cleanup": {"tolerances": [{"name": "gap", "tolerance": null}]}}"#;
    let loaded: crate::app::config::AppConfig = serde_json::from_str(json).unwrap();
    assert!(
        loaded.show_command_history,
        "the rest of the profile is kept"
    );
    assert_eq!(loaded.geometry_cleanup, None);
}

#[test]
fn the_proposed_tolerance_has_at_most_six_decimals() {
    // Lengths 1, 1 and 2: the mean is 4/3, 1% of it 0.013333...
    let (mut app, _) = app();
    let a = line(&mut app, [0.0, 0.0], [1.0, 0.0]);
    let b = line(&mut app, [0.0, 5.0], [1.0, 5.0]);
    let c = line(&mut app, [0.0, 9.0], [2.0, 9.0]);
    scan(&mut app, &[a, b, c]);
    let tolerances = app.palettes.geometry_cleanup.scan.as_ref().unwrap().tolerances;
    assert_eq!(tolerances.gap, Some(0.013333));
}

#[test]
fn a_typed_tolerance_changes_only_its_own_type() {
    let (mut app, _) = app();
    errors_drawing(&mut app);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, "0.25".into()),
    );
    let parsed = app
        .palettes.geometry_cleanup
        .dialog
        .as_ref()
        .unwrap()
        .parsed()
        .unwrap();
    assert_eq!(parsed.tolerance(EndErrorKind::Gap), Some(0.25));
    assert_eq!(parsed.tolerance(EndErrorKind::Overshoot), Some(0.5198));
    assert_eq!(parsed.tolerance(EndErrorKind::Undershoot), Some(0.5198));
}

/// A line from `from`, `length` long, at `degrees`.
fn at(app: &mut OpenCADStudio, from: [f64; 2], degrees: f64, length: f64) -> Handle {
    let (sin, cos) = degrees.to_radians().sin_cos();
    line(app, from, [from[0] + length * cos, from[1] + length * sin])
}

/// The direction of a line in degrees, and its length.
fn direction(app: &OpenCADStudio, handle: Handle) -> (f64, f64) {
    let [a, b] = ends(app, handle);
    (
        (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees(),
        (b[0] - a[0]).hypot(b[1] - a[1]),
    )
}

fn fixes_of(app: &OpenCADStudio, kind: ErrorType) -> Vec<Fix> {
    findings(app)
        .iter()
        .find(|f| f.kind == kind)
        .expect("the error is listed")
        .fixes()
}

#[test]
fn rotate_at_start_turns_a_line_onto_its_angle_as_one_undo_step() {
    let (mut app, _) = app();
    let leaning = at(&mut app, [3.2, -1.7], 91.7, 12.4);
    let found = scan(&mut app, &[leaning]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].kind, ErrorType::AbsoluteAngle);
    assert_eq!(found[0].angle.map(|a| a.angle), Some(90.0));
    let before = ends(&app, leaning);
    fix(&mut app, ErrorType::AbsoluteAngle, Fix::RotateAtStart);
    let (angle, length) = direction(&app, leaning);
    assert!(near(ends(&app, leaning)[0], [3.2, -1.7]));
    assert!((angle - 90.0).abs() < 1e-9, "{angle}");
    assert!((length - 12.4).abs() < 1e-9, "{length}");
    assert!(findings(&app).is_empty(), "{:?}", findings(&app));
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(ends(&app, leaning), before);
}

#[test]
fn rotate_at_end_keeps_the_end_that_meets_a_wall_and_comes_first() {
    let (mut app, _) = app();
    let wall = line(&mut app, [2.7, -6.1], [2.7, 9.8]);
    let leaning = line(&mut app, [-2.9, 1.5], [2.7, 1.3]);
    scan(&mut app, &[wall, leaning]);
    assert_eq!(
        fixes_of(&app, ErrorType::AbsoluteAngle),
        [Fix::RotateAtEnd, Fix::RotateAtStart]
    );
    fix(&mut app, ErrorType::AbsoluteAngle, Fix::RotateAtEnd);
    let [start, end] = ends(&app, leaning);
    assert!(near(end, [2.7, 1.3]), "{end:?}");
    assert!((start[1] - 1.3).abs() < 1e-9, "{start:?}");
    assert!(
        (start[0] - (2.7 - 5.6f64.hypot(0.2))).abs() < 1e-9,
        "{start:?}"
    );
}

/// Two lines that meet at 88.5°: 9.1 long at 23°, then 6.7 long at 111.5°.
fn corner_drawing(app: &mut OpenCADStudio) -> [Handle; 2] {
    let long = at(app, [-4.3, 2.6], 23.0, 9.1);
    let meet = ends(app, long)[1];
    let short = at(app, meet, 111.5, 6.7);
    [long, short]
}

#[test]
fn rotate_shorter_and_longer_turn_one_line_about_the_meet_point() {
    for (fix_with, turned) in [(Fix::RotateShorter, 1), (Fix::RotateLonger, 0)] {
        let (mut app, _) = app();
        let lines = corner_drawing(&mut app);
        let meet = ends(&app, lines[0])[1];
        let found = scan(&mut app, &lines);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, ErrorType::RelativeAngle);
        assert!(near(found[0].location, meet));
        assert_eq!(
            fixes_of(&app, ErrorType::RelativeAngle),
            [Fix::RotateShorter, Fix::RotateLonger]
        );
        let kept = ends(&app, lines[1 - turned]);
        let (_, length) = direction(&app, lines[turned]);
        fix(&mut app, ErrorType::RelativeAngle, fix_with);
        assert_eq!(ends(&app, lines[1 - turned]), kept, "{fix_with:?}");
        assert!(ends(&app, lines[turned]).iter().any(|&p| near(p, meet)));
        assert!((direction(&app, lines[turned]).1 - length).abs() < 1e-9);
        let between = direction(&app, lines[1]).0 - direction(&app, lines[0]).0;
        assert!((between - 90.0).abs() < 1e-9, "{fix_with:?}: {between}");
        let _ = app.update(Message::History(HistoryMsg::Undo));
        let between = direction(&app, lines[1]).0 - direction(&app, lines[0]).0;
        assert!((between - 88.5).abs() < 1e-9, "{fix_with:?}: {between}");
    }
}

#[test]
fn picking_a_relative_angle_selects_both_lines() {
    let (mut app, _) = app();
    let lines = corner_drawing(&mut app);
    scan(&mut app, &lines);
    let _ = app.update(Message::GeometryCleanup(GeometryCleanupMsg::Pick(0)));
    let mut expected = lines.to_vec();
    expected.sort_by_key(|handle| handle.value());
    assert_eq!(selected(&app), expected);
}

#[test]
fn a_rotate_repair_picks_the_next_angle_error() {
    let (mut app, _) = app();
    let first = at(&mut app, [3.2, -1.7], 91.7, 12.4);
    let second = at(&mut app, [-6.4, 8.8], 2.3, 7.9);
    scan(&mut app, &[first, second]);
    let _ = app.update(Message::GeometryCleanup(GeometryCleanupMsg::Pick(0)));
    fix(&mut app, ErrorType::AbsoluteAngle, Fix::RotateAtStart);
    let left: Vec<Handle> = findings(&app).iter().map(|f| f.handle).collect();
    assert_eq!(left, [second]);
    assert_eq!(picked(&app).map(|f| f.handle), Some(second));
}

#[test]
fn the_absolute_angle_is_measured_in_the_ucs() {
    let (mut app, i) = app();
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let mut ucs = document::tables::Ucs::new("GC-test");
    ucs.origin = Vector3::new(7.5, -3.5, 0.0);
    ucs.x_axis = Vector3::new(cos, sin, 0.0);
    ucs.y_axis = Vector3::new(-sin, cos, 0.0);
    app.tabs[i].active_ucs = Some(ucs);
    let on = at(&mut app, [1.4, 3.6], 30.0, 6.3);
    let off = at(&mut app, [-8.2, -5.7], 31.2, 4.9);
    let found = scan(&mut app, &[on, off]);
    let handles: Vec<Handle> = found.iter().map(|f| f.handle).collect();
    assert_eq!(handles, [off], "{found:?}");
    assert!((found[0].deviation - 1.2).abs() < 1e-9, "{found:?}");
}

#[test]
fn a_tilted_ucs_measures_the_absolute_angle_from_the_wcs_x_axis() {
    let (mut app, i) = app();
    // The UCS turned 30° about Z, then tilted 60° about the WCS X axis: its
    // X axis is 16.1° from the WCS X axis in plan.
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let (tilt_sin, tilt_cos) = 60f64.to_radians().sin_cos();
    let mut ucs = document::tables::Ucs::new("GC-tilted");
    ucs.origin = Vector3::new(7.5, -3.5, 0.0);
    ucs.x_axis = Vector3::new(cos, sin * tilt_cos, sin * tilt_sin);
    ucs.y_axis = Vector3::new(-sin, cos * tilt_cos, cos * tilt_sin);
    app.tabs[i].active_ucs = Some(ucs);
    let leaning = at(&mut app, [1.4, 3.6], 88.8, 6.3);
    let found = scan(&mut app, &[leaning]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!((found[0].deviation - 1.2).abs() < 1e-9, "{found:?}");
}

#[test]
fn saved_settings_without_angle_rows_find_no_angle_errors() {
    let (mut app, _) = app();
    let leaning = at(&mut app, [3.2, -1.7], 91.7, 12.4);
    let mut settings = CleanupSettings::default();
    settings.set(EndErrorKind::Gap, Some(0.5));
    app.palettes.geometry_cleanup.settings = Some(settings);
    assert!(scan(&mut app, &[leaning]).is_empty());
}

#[test]
fn the_palette_lists_the_angle_types_after_the_length_types() {
    let (mut app, _) = app();
    let mut objects = errors_drawing(&mut app).to_vec();
    objects.extend(corner_drawing(&mut app));
    objects.push(at(&mut app, [3.2, -31.7], 91.7, 12.4));
    // The tolerance of the length drawing alone: the short lines would
    // lower the proposed one below the overshoot.
    app.palettes.geometry_cleanup.settings = Some(CleanupSettings::proposed(0.5198));
    scan(&mut app, &objects);
    let scan = app.palettes.geometry_cleanup.scan.as_ref().unwrap();
    let kinds: Vec<ErrorType> = crate::ui::window::geometry_cleanup::groups(scan)
        .into_iter()
        .map(|(kind, _)| kind)
        .collect();
    assert_eq!(kinds, crate::ui::window::geometry_cleanup::TYPES);
}

#[test]
fn the_imported_file_name_is_kept_in_the_user_profile() {
    let (mut app, _) = app();
    app.palettes.geometry_cleanup.settings = Some(CleanupSettings::proposed(0.4));
    app.palettes.geometry_cleanup.settings_file = Some("drawings/cleanup.gcs".to_string());
    let json = serde_json::to_string(&app.current_config()).unwrap();
    let loaded: crate::app::config::AppConfig = serde_json::from_str(&json).unwrap();
    let (mut other, _) = self::app();
    other.apply_config(loaded);
    assert_eq!(
        other.palettes.geometry_cleanup.settings_file.as_deref(),
        Some("drawings/cleanup.gcs")
    );
}

#[test]
fn the_dialog_writes_back_the_fields_that_ocs_does_not_know() {
    let (mut app, _) = app();
    let mut settings = CleanupSettings::proposed(0.4);
    settings
        .extra
        .insert("version".to_string(), serde_json::json!(2));
    let gap = settings
        .tolerances
        .iter_mut()
        .find(|row| row.name == "gap")
        .unwrap();
    gap.extra
        .insert("enabled".to_string(), serde_json::json!(true));
    app.palettes.geometry_cleanup.settings = Some(settings);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, "0.7".to_string()),
    );
    let parsed = app
        .palettes.geometry_cleanup
        .dialog
        .as_ref()
        .unwrap()
        .parsed()
        .unwrap();
    assert_eq!(parsed.extra["version"], 2);
    let gap = parsed
        .tolerances
        .iter()
        .find(|row| row.name == "gap")
        .unwrap();
    assert_eq!(gap.tolerance, 0.7);
    assert_eq!(gap.extra["enabled"], true);
}

#[test]
fn the_title_bar_close_of_the_settings_dialog_drops_its_changes() {
    let (mut app, _) = app();
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsTolerance(EndErrorKind::Gap, "0.7".to_string()),
    );
    let _ = app.update(Message::CloseModal);
    assert!(app.active_modal.is_none());
    assert!(
        app.palettes.geometry_cleanup.dialog.is_none(),
        "the changes are dropped"
    );
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    assert_ne!(
        app.palettes.geometry_cleanup.dialog.as_ref().unwrap().rows[0].1,
        "0.7",
        "the dialog opens with the saved settings"
    );
}

/// The dialog's settings, which must be complete.
fn dialog_settings(app: &OpenCADStudio) -> CleanupSettings {
    app.palettes.geometry_cleanup
        .dialog
        .as_ref()
        .unwrap()
        .parsed()
        .expect("every box holds a value it can take")
}

/// The standard angles of one angle type of `settings`, with their
/// tolerances.
fn standards(settings: &CleanupSettings, kind: AngleErrorKind) -> Vec<(f64, f64)> {
    let angles = settings.angle_tolerances();
    let rows = match kind {
        Absolute => angles.absolute,
        Relative => angles.relative,
    };
    rows.iter().map(|row| (row.angle, row.tolerance)).collect()
}

#[test]
fn the_dialog_shows_the_angle_rows_of_the_settings() {
    let (mut app, _) = app();
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    let dialog = app.palettes.geometry_cleanup.dialog.as_ref().unwrap();
    let rows: Vec<_> = dialog
        .angles
        .iter()
        .map(|row| (row.kind, row.angle.as_str(), row.tolerance.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            (Absolute, "0", "5"),
            (Absolute, "90", "5"),
            (Relative, "0", "5"),
            (Relative, "90", "5"),
        ]
    );
}

#[test]
fn a_changed_angle_row_is_saved_and_scanned() {
    let (mut app, _) = app();
    let off = at(&mut app, [0.0, 0.0], 44.0, 10.0);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsAngle(1, "45".to_string()),
    );
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsAngleTolerance(1, "2.5".to_string()),
    );
    settings_msg(&mut app, GeometryCleanupMsg::SettingsScan);
    let saved = app.palettes.geometry_cleanup.settings.as_ref().expect("saved");
    assert_eq!(standards(saved, Absolute), [(0.0, 5.0), (45.0, 2.5)]);
    let found = findings(&app);
    assert!(
        found
            .iter()
            .any(|f| f.handle == off && f.kind == ErrorType::AbsoluteAngle),
        "{found:?}"
    );
}

#[test]
fn an_angle_from_0_up_to_180_is_taken_and_any_other_keeps_scan_off() {
    let (mut app, _) = app();
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    for (typed, taken) in [
        ("0", true),
        ("179.5", true),
        (" 30 ", true),
        ("180", false),
        ("-1", false),
        ("x", false),
        ("", false),
    ] {
        settings_msg(
            &mut app,
            GeometryCleanupMsg::SettingsAngle(0, typed.to_string()),
        );
        let parsed = app.palettes.geometry_cleanup.dialog.as_ref().unwrap().parsed();
        assert_eq!(parsed.is_some(), taken, "{typed:?}");
    }
}

#[test]
fn an_angle_tolerance_below_zero_keeps_scan_off_and_zero_becomes_the_minimum() {
    let (mut app, _) = app();
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsAngleTolerance(0, "-1".to_string()),
    );
    assert!(app
        .palettes.geometry_cleanup
        .dialog
        .as_ref()
        .unwrap()
        .parsed()
        .is_none());
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsAngleTolerance(0, "0".to_string()),
    );
    assert_eq!(
        standards(&dialog_settings(&app), Absolute)[0],
        (
            0.0,
            crate::modules::manage::geometry_cleanup_settings::MIN_TOLERANCE
        )
    );
}

#[test]
fn a_removed_angle_row_is_not_saved() {
    let (mut app, _) = app();
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(&mut app, GeometryCleanupMsg::SettingsRemoveAngle(0));
    let settings = dialog_settings(&app);
    assert_eq!(standards(&settings, Absolute), [(90.0, 5.0)]);
    assert_eq!(standards(&settings, Relative), [(0.0, 5.0), (90.0, 5.0)]);
}

#[test]
fn removing_an_angle_row_that_is_gone_changes_nothing() {
    let (mut app, _) = app();
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    let before = app.palettes.geometry_cleanup.dialog.as_ref().unwrap().angles.clone();
    // A second click on the ✕ of the last row, after the row is gone.
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsRemoveAngle(before.len()),
    );
    assert_eq!(app.palettes.geometry_cleanup.dialog.as_ref().unwrap().angles, before);
}

#[test]
fn an_added_angle_row_waits_for_its_angle() {
    let (mut app, _) = app();
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(&mut app, GeometryCleanupMsg::SettingsAddAngle(Relative));
    let dialog = app.palettes.geometry_cleanup.dialog.as_ref().unwrap();
    let added = dialog.angles.last().unwrap();
    assert_eq!(
        (added.kind, added.angle.as_str(), added.tolerance.as_str()),
        (Relative, "", "5")
    );
    assert!(dialog.parsed().is_none(), "Scan waits for the angle");
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsAngle(4, "45".to_string()),
    );
    assert_eq!(
        standards(&dialog_settings(&app), Relative),
        [(0.0, 5.0), (90.0, 5.0), (45.0, 5.0)]
    );
}

#[test]
fn settings_with_no_angle_rows_open_with_none_and_get_none() {
    let (mut app, _) = app();
    let mut settings = CleanupSettings::proposed(0.4);
    settings
        .tolerances
        .retain(|row| !row.name.ends_with("-angle"));
    app.palettes.geometry_cleanup.settings = Some(settings);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    assert!(app
        .palettes.geometry_cleanup
        .dialog
        .as_ref()
        .unwrap()
        .angles
        .is_empty());
    let parsed = dialog_settings(&app);
    assert!(standards(&parsed, Absolute).is_empty());
    assert!(standards(&parsed, Relative).is_empty());
}

#[test]
fn a_changed_angle_row_keeps_the_fields_that_ocs_does_not_know() {
    let (mut app, _) = app();
    let mut settings = CleanupSettings::proposed(0.4);
    let row = settings
        .tolerances
        .iter_mut()
        .find(|row| row.name == "relative-angle" && row.sub_name == "90")
        .unwrap();
    row.extra
        .insert("enabled".to_string(), serde_json::json!(true));
    app.palettes.geometry_cleanup.settings = Some(settings);
    settings_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    settings_msg(
        &mut app,
        GeometryCleanupMsg::SettingsAngleTolerance(3, "1".to_string()),
    );
    let parsed = dialog_settings(&app);
    let row = parsed
        .tolerances
        .iter()
        .find(|row| row.name == "relative-angle" && row.sub_name == "90")
        .unwrap();
    assert_eq!(row.tolerance, 1.0);
    assert_eq!(row.extra["enabled"], true);
}

/// A LWPOLYLINE through `points`.
fn path(app: &mut OpenCADStudio, points: &[[f64; 2]], closed: bool) -> Handle {
    let mut polyline =
        LwPolyline::from_points(points.iter().map(|p| Vector2::new(p[0], p[1])).collect());
    polyline.is_closed = closed;
    add(app, EntityType::LwPolyline(polyline))
}

fn vertices(app: &OpenCADStudio, handle: Handle) -> Vec<[f64; 2]> {
    match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
        Some(EntityType::LwPolyline(polyline)) => polyline
            .vertices
            .iter()
            .map(|v| [v.location.x, v.location.y])
            .collect(),
        other => panic!("{other:?}"),
    }
}

/// 20 along the X axis from the origin, then 10 at 91.7°.
fn bent_points() -> [[f64; 2]; 3] {
    let (sin, cos) = 91.7f64.to_radians().sin_cos();
    [[0.0, 0.0], [20.0, 0.0], [20.0 + 10.0 * cos, 10.0 * sin]]
}

#[test]
fn rotate_at_start_turns_a_polyline_segment_about_its_first_vertex() {
    let (mut app, i) = app();
    let points = bent_points();
    let handle = path(&mut app, &points, false);
    let found = scan(&mut app, &[handle]);
    let absolute = found
        .iter()
        .find(|f| f.kind == ErrorType::AbsoluteAngle)
        .expect("listed");
    assert_eq!(absolute.angle.unwrap().segment, Some(1), "{found:?}");
    fix(&mut app, ErrorType::AbsoluteAngle, Fix::RotateAtStart);
    let after = vertices(&app, handle);
    assert_eq!(after[0], points[0]);
    assert_eq!(after[1], points[1], "the pivot stays");
    assert!(near(after[2], [20.0, 10.0]), "{after:?}");
    assert_eq!(app.tabs[i].history.undo_stack.len(), 1, "one undo step");
}

#[test]
fn rotate_at_end_moves_the_first_vertex_and_the_segment_before_keeps_its_start() {
    let (mut app, _) = app();
    let points = bent_points();
    let handle = path(&mut app, &points, false);
    scan(&mut app, &[handle]);
    fix(&mut app, ErrorType::AbsoluteAngle, Fix::RotateAtEnd);
    let after = vertices(&app, handle);
    assert_eq!(after[0], points[0], "the segment before keeps its start");
    assert_eq!(after[2], points[2], "the pivot stays");
    assert!(
        near(after[1], [points[2][0], points[2][1] - 10.0]),
        "{after:?}"
    );
}

#[test]
fn rotate_shorter_turns_the_shorter_segment_about_the_vertex_they_share() {
    let (mut app, _) = app();
    let points = bent_points();
    let handle = path(&mut app, &points, false);
    scan(&mut app, &[handle]);
    fix(&mut app, ErrorType::RelativeAngle, Fix::RotateShorter);
    let after = vertices(&app, handle);
    assert_eq!(&after[..2], &points[..2]);
    assert!(near(after[2], [20.0, 10.0]), "{after:?}");
}

#[test]
fn two_segments_of_one_polyline_are_two_errors() {
    let (mut app, _) = app();
    let [a, b, c] = bent_points();
    let (sin, cos) = 181.7f64.to_radians().sin_cos();
    let handle = path(
        &mut app,
        &[a, b, c, [c[0] + 15.0 * cos, c[1] + 15.0 * sin]],
        false,
    );
    let found = scan(&mut app, &[handle]);
    let absolute: Vec<&Finding> = found
        .iter()
        .filter(|f| f.kind == ErrorType::AbsoluteAngle)
        .collect();
    let segments: Vec<_> = absolute.iter().map(|f| f.angle.unwrap().segment).collect();
    assert_eq!(segments, [Some(1), Some(2)], "{found:?}");
    assert!(!absolute[0].same_error(absolute[1]));
}

#[test]
fn the_closing_segment_of_a_closed_polyline_turns_both_its_vertices() {
    let (mut app, _) = app();
    let points = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.3, 10.0]];
    let handle = path(&mut app, &points, true);
    let entity = app.tabs[app.active_tab]
        .scene
        .session.document
        .get_entity(handle)
        .unwrap()
        .clone();
    let cleanup = crate::modules::manage::geometry_cleanup::straight_part;
    assert_eq!(cleanup(&entity, Some(3)), Some([points[3], points[0]]));
    assert_eq!(cleanup(&entity, Some(4)), None, "a closed square has 4");
    let turned = crate::modules::manage::geometry_cleanup::rotated_part(
        &entity,
        Some(3),
        [5.0, 5.0],
        std::f64::consts::FRAC_PI_2,
    )
    .unwrap();
    let EntityType::LwPolyline(turned) = turned else {
        panic!("a polyline")
    };
    let at = |n: usize| [turned.vertices[n].location.x, turned.vertices[n].location.y];
    assert!(near(at(3), [0.0, 0.3]), "{:?}", at(3));
    assert!(near(at(0), [10.0, 0.0]), "{:?}", at(0));
    assert_eq!([at(1), at(2)], [points[1], points[2]]);
}

/// An elliptical arc on the ellipse with radii 10 (along X) and 5 at the
/// origin.
fn elliptical(app: &mut OpenCADStudio, start: f64, end: f64) -> Handle {
    let mut ellipse = document::entities::Ellipse::from_center_axes(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
        0.5,
    );
    ellipse.start_parameter = start;
    ellipse.end_parameter = end;
    add(app, EntityType::Ellipse(Box::new(ellipse)))
}

fn parameters(app: &OpenCADStudio, handle: Handle) -> (f64, f64) {
    match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
        Some(EntityType::Ellipse(ellipse)) => (ellipse.start_parameter, ellipse.end_parameter),
        other => panic!("{other:?}"),
    }
}

#[test]
fn extend_runs_an_elliptical_arc_round_its_ellipse_to_the_wall() {
    let (mut app, i) = app();
    let arc = elliptical(&mut app, 0.0, std::f64::consts::FRAC_PI_2);
    // Within the drawing's proposed tolerance (0.2, 1% of the wall).
    let wall = line(&mut app, [-0.1, -10.0], [-0.1, 10.0]);
    let kinds: Vec<ErrorType> = scan(&mut app, &[arc, wall])
        .iter()
        .map(|f| f.kind)
        .collect();
    assert_eq!(kinds, [ErrorType::Undershoot]);
    fix(&mut app, EndErrorKind::Undershoot, Fix::Extend);
    let (start, end) = parameters(&app, arc);
    assert_eq!(start, 0.0, "the other end stays");
    assert!((10.0 * end.cos() + 0.1).abs() < 1e-6, "on the wall: {end}");
    assert_eq!(app.tabs[i].history.undo_stack.len(), 1, "one undo step");
}

#[test]
fn trim_cuts_the_start_of_an_elliptical_arc_back_to_the_line_it_crosses() {
    let (mut app, _) = app();
    // From just below the X axis: the start crosses the line y = 0.
    let arc = elliptical(&mut app, -0.03, 1.0);
    let wall = line(&mut app, [0.0, 0.0], [20.0, 0.0]);
    let kinds: Vec<ErrorType> = scan(&mut app, &[arc, wall])
        .iter()
        .map(|f| f.kind)
        .collect();
    assert_eq!(kinds, [ErrorType::Overshoot]);
    fix(&mut app, EndErrorKind::Overshoot, Fix::Trim);
    let (start, end) = parameters(&app, arc);
    assert!(
        start.abs() < 1e-6 || (start - std::f64::consts::TAU).abs() < 1e-6,
        "{start}"
    );
    assert_eq!(end, 1.0, "the other end stays");
}

#[test]
fn a_gap_at_an_elliptical_arc_offers_no_stretch() {
    let (mut app, _) = app();
    let arc = elliptical(&mut app, 0.0, 1.0);
    // Within the drawing's proposed tolerance (0.1, 1% of the line).
    let other = line(&mut app, [10.05, 0.0], [20.0, 0.0]);
    let found = scan(&mut app, &[arc, other]);
    let gap = found
        .iter()
        .find(|f| f.kind == ErrorType::Gap)
        .expect("listed");
    assert_eq!(gap.handle, arc, "{found:?}");
    assert_eq!(gap.fixes(), [Fix::Move]);
    let before = parameters(&app, arc);
    fix(&mut app, EndErrorKind::Gap, Fix::Stretch);
    assert_eq!(parameters(&app, arc), before, "Stretch changes nothing");
}

#[test]
fn an_elliptical_arc_off_the_xy_plane_is_not_read() {
    let (mut app, i) = app();
    let raised = elliptical(&mut app, 0.0, 1.0);
    let tilted = elliptical(&mut app, 0.0, 1.0);
    for (handle, change) in [
        (raised, Vector3::new(0.0, 0.0, 2.0)),
        (tilted, Vector3::new(0.0, 1.0, 0.0)),
    ] {
        let Some(EntityType::Ellipse(ellipse)) = app.tabs[i].scene.session.document.get_entity_mut(handle)
        else {
            panic!("an ellipse")
        };
        if handle == raised {
            ellipse.center = change;
        } else {
            ellipse.normal = change;
        }
    }
    let document = &app.tabs[i].scene.session.document;
    for handle in [raised, tilted] {
        assert!(!crate::modules::manage::geometry_cleanup::is_candidate(
            document, handle
        ));
    }
}

#[test]
fn a_whole_ellipse_is_not_read() {
    let (mut app, i) = app();
    let whole = elliptical(&mut app, 0.0, std::f64::consts::TAU);
    let document = &app.tabs[i].scene.session.document;
    assert!(!crate::modules::manage::geometry_cleanup::is_candidate(
        document, whole
    ));
}

/// A 2D POLYLINE through `points`.
fn heavy(app: &mut OpenCADStudio, points: &[[f64; 2]], fit: bool) -> Handle {
    let mut polyline = document::entities::Polyline2D::new();
    for p in points {
        polyline.add_vertex(document::entities::Vertex2D::new(Vector3::new(
            p[0], p[1], 0.0,
        )));
    }
    if fit {
        polyline.flags = document::entities::PolylineFlags::CURVE_FIT;
    }
    add(app, EntityType::Polyline2D(Box::new(polyline)))
}

fn heavy_vertices(app: &OpenCADStudio, handle: Handle) -> Vec<[f64; 2]> {
    match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
        Some(EntityType::Polyline2D(polyline)) => polyline
            .vertices
            .iter()
            .map(|v| [v.location.x, v.location.y])
            .collect(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_2d_polyline_is_extended_at_its_end() {
    let (mut app, _) = app();
    let wall = line(&mut app, [10.0, -100.0], [10.0, 100.0]);
    let handle = heavy(&mut app, &[[0.0, 5.0], [0.0, 0.0], [9.7, 0.0]], false);
    let kinds: Vec<ErrorType> = scan(&mut app, &[wall, handle])
        .iter()
        .map(|f| f.kind)
        .collect();
    assert_eq!(kinds, [ErrorType::Undershoot]);
    fix(&mut app, EndErrorKind::Undershoot, Fix::Extend);
    let after = heavy_vertices(&app, handle);
    assert!(near(after[2], [10.0, 0.0]), "{after:?}");
    assert_eq!(&after[..2], &[[0.0, 5.0], [0.0, 0.0]]);
}

#[test]
fn a_2d_polyline_segment_off_an_angle_turns_about_its_vertex() {
    let (mut app, _) = app();
    let points = bent_points();
    let handle = heavy(&mut app, &points, false);
    scan(&mut app, &[handle]);
    fix(&mut app, ErrorType::AbsoluteAngle, Fix::RotateAtStart);
    let after = heavy_vertices(&app, handle);
    assert_eq!(&after[..2], &points[..2]);
    assert!(near(after[2], [20.0, 10.0]), "{after:?}");
}

#[test]
fn a_fit_2d_polyline_is_not_read() {
    let (mut app, i) = app();
    let handle = heavy(&mut app, &bent_points(), true);
    let document = &app.tabs[i].scene.session.document;
    assert!(!crate::modules::manage::geometry_cleanup::is_candidate(
        document, handle
    ));
}

fn cleanup_msg(app: &mut OpenCADStudio, m: GeometryCleanupMsg) {
    let _ = app.update(Message::GeometryCleanup(m));
}

fn kept(app: &OpenCADStudio) -> Vec<Finding> {
    app.palettes.geometry_cleanup
        .scan
        .as_ref()
        .map(|scan| scan.kept.clone())
        .unwrap_or_default()
}

fn index_of(app: &OpenCADStudio, kind: ErrorType) -> usize {
    findings(app)
        .iter()
        .position(|finding| finding.kind == kind)
        .expect("the error is listed")
}

#[test]
fn keep_takes_an_error_off_the_list_and_leaves_the_drawing_as_it_is() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    let over = objects[1];
    let before = ends(&app, over);
    let listed = scan(&mut app, &objects).len();
    let index = index_of(&app, ErrorType::Overshoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(index));
    let after: Vec<ErrorType> = findings(&app).iter().map(|f| f.kind).collect();
    assert_eq!(after.len(), listed - 1);
    assert!(!after.contains(&ErrorType::Overshoot), "{after:?}");
    let kept = kept(&app);
    assert_eq!(kept.len(), 1);
    assert_eq!((kept[0].kind, kept[0].handle), (ErrorType::Overshoot, over));
    assert_eq!(ends(&app, over), before, "the drawing does not change");
}

#[test]
fn a_kept_error_stays_off_the_list_in_a_new_scan() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    let index = index_of(&app, ErrorType::Undershoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(index));
    let again = scan(&mut app, &objects);
    assert!(again.iter().all(|f| f.kind != ErrorType::Undershoot));
    assert_eq!(kept(&app).len(), 1);
}

#[test]
fn keep_picks_the_next_error() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    // The first two rows of the palette, top to bottom.
    let rows = crate::ui::window::geometry_cleanup::rows(
        &app.palettes.geometry_cleanup,
        app.palettes.geometry_cleanup.scan.as_ref().unwrap(),
    );
    let (index, next) = (rows[0], findings(&app)[rows[1]]);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(index));
    let picked = app.palettes.geometry_cleanup.picked.expect("an error is picked");
    assert!(findings(&app)[picked].same_error(&next));
}

#[test]
fn keep_gives_a_drawing_with_no_fingerprint_one() {
    let (mut app, i) = app();
    app.tabs[i].scene.session.document.header.fingerprint_guid.clear();
    app.tabs[i].dirty = false;
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    let index = index_of(&app, ErrorType::Gap);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(index));
    let id = app.tabs[i].scene.session.document.header.fingerprint_guid.clone();
    assert!(!id.is_empty());
    assert!(
        app.tabs[i].dirty,
        "the new fingerprint is saved with the drawing"
    );
    assert_eq!(app.palettes.geometry_cleanup.kept[&id].len(), 1);
}

#[test]
fn a_kept_error_is_kept_only_in_its_own_drawing() {
    let (mut app, first) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    let index = index_of(&app, ErrorType::Overshoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(index));
    // A second drawing with the same objects, so with the same handles.
    let _ = app.update(Message::Tab(TabMsg::New));
    let second = app.active_tab;
    assert_ne!(first, second);
    app.tabs[second].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let others = errors_drawing(&mut app);
    assert_eq!(others, objects, "the same handles");
    assert_ne!(
        app.tabs[first].scene.session.document.header.fingerprint_guid,
        app.tabs[second].scene.session.document.header.fingerprint_guid
    );
    let found = scan(&mut app, &others);
    assert!(found.iter().any(|f| f.kind == ErrorType::Overshoot));
    assert!(kept(&app).is_empty());
}

#[test]
fn restore_lists_a_kept_error_again() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    let listed = scan(&mut app, &objects).len();
    let gap = index_of(&app, ErrorType::Gap);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(gap));
    let over = index_of(&app, ErrorType::Overshoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(over));
    assert_eq!(kept(&app).len(), 2);
    let at = kept(&app)
        .iter()
        .position(|f| f.kind == ErrorType::Gap)
        .unwrap();
    cleanup_msg(&mut app, GeometryCleanupMsg::Restore(at));
    assert_eq!(findings(&app).len(), listed - 1);
    assert!(findings(&app).iter().any(|f| f.kind == ErrorType::Gap));
    assert_eq!(kept(&app).len(), 1);
    assert_eq!(kept(&app)[0].kind, ErrorType::Overshoot);
}

#[test]
fn restore_all_lists_every_kept_error_of_the_drawing_again() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    let listed = scan(&mut app, &objects).len();
    for kind in [ErrorType::Gap, ErrorType::Undershoot] {
        let index = index_of(&app, kind);
        cleanup_msg(&mut app, GeometryCleanupMsg::Keep(index));
    }
    app.palettes.geometry_cleanup
        .kept
        .insert("{OTHER DRAWING}".into(), vec![kept(&app)[0].identity()]);
    cleanup_msg(&mut app, GeometryCleanupMsg::RestoreAll);
    assert_eq!(findings(&app).len(), listed);
    assert!(kept(&app).is_empty());
    let id = &app.tabs[i].scene.session.document.header.fingerprint_guid;
    assert!(!app.palettes.geometry_cleanup.kept.contains_key(id));
    assert!(
        app.palettes.geometry_cleanup.kept.contains_key("{OTHER DRAWING}"),
        "the marks of other drawings stay"
    );
}

#[test]
fn the_mark_of_an_erased_object_is_dropped_at_the_next_scan() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    let index = index_of(&app, ErrorType::Overshoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(index));
    let over = objects[1];
    app.tabs[i].scene.erase_entities(&[over]);
    scan(&mut app, &objects);
    let id = &app.tabs[i].scene.session.document.header.fingerprint_guid;
    assert!(!app.palettes.geometry_cleanup.kept.contains_key(id));
}

#[test]
fn the_kept_errors_are_in_the_user_profile() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    let index = index_of(&app, ErrorType::Overshoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(index));
    let json = serde_json::to_string(&app.current_config()).unwrap();
    let loaded: crate::app::config::AppConfig = serde_json::from_str(&json).unwrap();
    let id = app.tabs[i].scene.session.document.header.fingerprint_guid.clone();
    assert_eq!(loaded.geometry_cleanup_kept[&id].len(), 1);
    let (mut other, j) = self::app();
    other.apply_config(loaded);
    other.tabs[j].scene.session.document.header.fingerprint_guid = id;
    let others = errors_drawing(&mut other);
    let found = scan(&mut other, &others);
    assert!(found.iter().all(|f| f.kind != ErrorType::Overshoot));
    assert_eq!(kept(&other).len(), 1);
}

#[test]
fn a_profile_with_kept_errors_that_cannot_be_read_keeps_the_rest() {
    let json = r#"{"show_command_history": true,
        "geometry_cleanup_kept": {"{A}": [{"kind": "NoSuchType"}]}}"#;
    let loaded: crate::app::config::AppConfig = serde_json::from_str(json).unwrap();
    assert!(
        loaded.show_command_history,
        "the rest of the profile is kept"
    );
    assert!(loaded.geometry_cleanup_kept.is_empty());
}

#[test]
fn a_relative_angle_is_kept_for_its_own_pair_of_lines() {
    let (mut app, _) = app();
    // One line meets two others, each 3° off a right angle.
    let base = line(&mut app, [0.0, 0.0], [100.0, 0.0]);
    let tilt = 3f64.to_radians();
    let a = line(
        &mut app,
        [20.0, 0.0],
        [20.0 + 50.0 * tilt.sin(), 50.0 * tilt.cos()],
    );
    let b = line(
        &mut app,
        [80.0, 0.0],
        [80.0 - 50.0 * tilt.sin(), 50.0 * tilt.cos()],
    );
    let objects = [base, a, b];
    let relative = |app: &OpenCADStudio| {
        findings(app)
            .into_iter()
            .filter(|f| f.kind == ErrorType::RelativeAngle)
            .collect::<Vec<_>>()
    };
    scan(&mut app, &objects);
    assert_eq!(relative(&app).len(), 2, "{:?}", findings(&app));
    let index = index_of(&app, ErrorType::RelativeAngle);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(index));
    assert_eq!(relative(&app).len(), 1, "the other pair is still listed");
}

/// The errors drawing in the open palette, scanned, with the view zoomed
/// to it.
fn markers_drawing(app: &mut OpenCADStudio) -> [Handle; 5] {
    let objects = errors_drawing(app);
    let _ = app.dispatch_command("GEOMETRYCLEANUPOPEN");
    scan(app, &objects);
    app.handle_zoom_to_window(
        glam::DVec3::new(-70.0, -110.0, 0.0),
        glam::DVec3::new(20.0, 110.0, 0.0),
    );
    objects
}

fn marker_of(app: &OpenCADStudio, kind: ErrorType) -> (usize, iced::Point) {
    let index = index_of(app, kind);
    let at = app
        .geometry_cleanup_markers(app.active_tab)
        .into_iter()
        .find(|(marker, _)| *marker == index)
        .expect("the error has a marker")
        .1;
    (index, at)
}

#[test]
fn each_error_in_view_has_a_marker_at_its_place() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let markers = app.geometry_cleanup_markers(i);
    assert_eq!(markers.len(), findings(&app).len());
    let (vw, vh) = app.tabs[i].scene.selection.borrow().view.vp_size;
    let tile = app.tabs[i].scene.active_model_tile_bounds(vw, vh);
    for (index, at) in markers {
        let [x, y] = findings(&app)[index].location;
        let expected = app.tabs[i]
            .scene
            .view_state.camera
            .borrow()
            .project(glam::DVec3::new(x, y, 0.0), tile)
            .unwrap();
        assert!((at.x - tile.x - expected.x).abs() < 1e-3);
        assert!((at.y - tile.y - expected.y).abs() < 1e-3);
    }
}

#[test]
fn an_error_out_of_view_has_no_marker() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    // Only the overshoot at (10, 50) is in this window.
    app.handle_zoom_to_window(
        glam::DVec3::new(5.0, 45.0, 0.0),
        glam::DVec3::new(15.0, 55.0, 0.0),
    );
    let markers = app.geometry_cleanup_markers(i);
    let kinds: Vec<ErrorType> = markers
        .iter()
        .map(|(index, _)| findings(&app)[*index].kind)
        .collect();
    assert_eq!(kinds, vec![ErrorType::Overshoot]);
}

#[test]
fn there_are_no_markers_while_the_palette_is_closed_or_a_command_runs() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    assert!(!app.geometry_cleanup_markers(i).is_empty());
    let _ = app.dispatch_command("LINE");
    assert!(app.tabs[i].active_cmd.is_some());
    assert!(app.geometry_cleanup_markers(i).is_empty());
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let _ = app.dispatch_command("GEOMETRYCLEANUPCLOSE");
    assert!(app.geometry_cleanup_markers(i).is_empty());
}

#[test]
fn the_pointer_on_a_marker_opens_its_menu_and_off_it_closes_the_menu() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let (index, at) = marker_of(&app, ErrorType::Overshoot);
    let near = iced::Point::new(at.x + 5.0, at.y - 3.0);
    app.geometry_cleanup_pointer(i, near);
    assert_eq!(app.palettes.geometry_cleanup.menu, Some(index));
    assert!(app.geometry_cleanup_marker_menu(i).is_some());
    app.geometry_cleanup_pointer(i, iced::Point::new(at.x + 40.0, at.y));
    assert_eq!(app.palettes.geometry_cleanup.menu, None);
}

#[test]
fn the_menu_stays_open_while_the_pointer_is_on_it() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let (index, at) = marker_of(&app, ErrorType::Undershoot);
    app.geometry_cleanup_pointer(i, at);
    cleanup_msg(&mut app, GeometryCleanupMsg::MenuHover(true));
    app.geometry_cleanup_pointer(i, iced::Point::new(at.x + 60.0, at.y + 30.0));
    assert_eq!(app.palettes.geometry_cleanup.menu, Some(index));
    cleanup_msg(&mut app, GeometryCleanupMsg::MenuHover(false));
    app.geometry_cleanup_pointer(i, iced::Point::new(at.x + 200.0, at.y + 30.0));
    assert_eq!(app.palettes.geometry_cleanup.menu, None);
}

#[test]
fn the_pointer_out_of_reach_of_a_marker_opens_no_menu() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let (_, at) = marker_of(&app, ErrorType::Overshoot);
    let reach = crate::ui::window::geometry_cleanup::MARKER_REACH;
    app.geometry_cleanup_pointer(i, iced::Point::new(at.x + reach + 2.0, at.y));
    assert_eq!(app.palettes.geometry_cleanup.menu, None);
}

#[test]
fn the_menu_opens_at_its_own_marker() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let markers = app.geometry_cleanup_markers(i);
    assert!(markers.len() > 1);
    for (index, at) in markers {
        app.geometry_cleanup_pointer(i, at);
        assert_eq!(app.palettes.geometry_cleanup.menu, Some(index));
        let (place, _) = app.geometry_cleanup_marker_menu(i).expect("the menu");
        assert_eq!(place, at);
    }
}

#[test]
fn of_markers_near_each_other_the_pointer_opens_the_nearest() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    // Far out, all the markers are a few pixels apart.
    app.handle_zoom_to_window(
        glam::DVec3::new(-20000.0, -20000.0, 0.0),
        glam::DVec3::new(20000.0, 20000.0, 0.0),
    );
    let markers = app.geometry_cleanup_markers(i);
    let reach = crate::ui::window::geometry_cleanup::MARKER_REACH;
    let (a, b) = markers
        .iter()
        .flat_map(|a| markers.iter().map(move |b| (a, b)))
        .find(|(a, b)| {
            let d = (a.1.x - b.1.x).hypot(a.1.y - b.1.y);
            d > 0.5 && d <= reach
        })
        .expect("two markers in reach of each other");
    for (index, at) in [a, b] {
        app.geometry_cleanup_pointer(i, *at);
        let open = app.palettes.geometry_cleanup.menu.expect("a menu");
        let open_at = markers.iter().find(|(m, _)| *m == open).unwrap().1;
        assert_eq!(open_at, *at, "marker {index}");
    }
}

#[test]
fn the_pointer_moving_on_the_open_marker_keeps_the_preview() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let (index, at) = marker_of(&app, ErrorType::Overshoot);
    app.geometry_cleanup_pointer(i, at);
    cleanup_msg(
        &mut app,
        GeometryCleanupMsg::Preview(Some((index, Fix::Trim))),
    );
    app.geometry_cleanup_pointer(i, iced::Point::new(at.x + 1.0, at.y + 1.0));
    assert_eq!(app.palettes.geometry_cleanup.menu, Some(index));
    assert_eq!(app.palettes.geometry_cleanup.preview, Some((index, Fix::Trim)));
}

#[test]
fn the_preview_of_a_repair_shows_its_result_and_does_not_change_the_drawing() {
    let (mut app, i) = app();
    let objects = markers_drawing(&mut app);
    let over = objects[1];
    let before = ends(&app, over);
    let index = index_of(&app, ErrorType::Overshoot);
    cleanup_msg(
        &mut app,
        GeometryCleanupMsg::Preview(Some((index, Fix::Trim))),
    );
    let scene = &app.tabs[i].scene;
    assert!(
        scene.entity_temporarily_hidden(over),
        "the object is hidden"
    );
    assert!(!scene.previews.preview_wires.is_empty(), "its result is drawn");
    // The preview line ends at the wall (x = 10), where Trim puts it.
    let xs: Vec<f32> = scene
        .previews.preview_wires
        .iter()
        .flat_map(|wire| wire.points.iter().map(|p| p[0]))
        .collect();
    let right = xs.iter().copied().fold(f32::MIN, f32::max);
    assert!((right - 10.0).abs() < 1e-3, "{xs:?}");
    assert_eq!(ends(&app, over), before, "the drawing does not change");
    cleanup_msg(&mut app, GeometryCleanupMsg::Preview(None));
    let scene = &app.tabs[i].scene;
    assert!(!scene.entity_temporarily_hidden(over));
    assert!(scene.previews.preview_wires.is_empty());
}

#[test]
fn a_repair_from_the_menu_ends_the_menu_and_the_preview() {
    let (mut app, i) = app();
    let objects = markers_drawing(&mut app);
    let over = objects[1];
    let (index, at) = marker_of(&app, ErrorType::Overshoot);
    app.geometry_cleanup_pointer(i, at);
    cleanup_msg(
        &mut app,
        GeometryCleanupMsg::Preview(Some((index, Fix::Trim))),
    );
    cleanup_msg(&mut app, GeometryCleanupMsg::Fix(index, Fix::Trim));
    assert!(
        near(ends(&app, over)[1], [10.0, 50.0]),
        "the repair is made"
    );
    assert_eq!(app.palettes.geometry_cleanup.menu, None);
    assert_eq!(app.palettes.geometry_cleanup.preview, None);
    let scene = &app.tabs[i].scene;
    assert!(!scene.entity_temporarily_hidden(over));
    assert!(scene.previews.preview_wires.is_empty());
}

#[test]
fn keep_from_the_menu_ends_the_menu() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let (index, at) = marker_of(&app, ErrorType::Gap);
    app.geometry_cleanup_pointer(i, at);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(index));
    assert_eq!(app.palettes.geometry_cleanup.menu, None);
    assert!(findings(&app).iter().all(|f| f.kind != ErrorType::Gap));
}

#[test]
fn a_new_scan_ends_the_menu_of_the_old_list() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let (_, at) = marker_of(&app, ErrorType::Gap);
    app.geometry_cleanup_pointer(i, at);
    assert!(app.palettes.geometry_cleanup.menu.is_some());
    cleanup_msg(&mut app, GeometryCleanupMsg::Rescan);
    assert_eq!(app.palettes.geometry_cleanup.menu, None);
}

#[test]
fn the_preview_of_a_repair_that_the_error_does_not_offer_shows_nothing() {
    let (mut app, i) = app();
    let objects = markers_drawing(&mut app);
    let index = index_of(&app, ErrorType::Overshoot);
    cleanup_msg(
        &mut app,
        GeometryCleanupMsg::Preview(Some((index, Fix::Move))),
    );
    let scene = &app.tabs[i].scene;
    assert!(!scene.entity_temporarily_hidden(objects[1]));
    assert!(scene.previews.preview_wires.is_empty());
}

fn view_of(app: &OpenCADStudio) -> (f64, f64, f32) {
    let camera = app.tabs[app.active_tab].scene.view_state.camera.borrow();
    (camera.target.x, camera.target.y, camera.ortho_size())
}

fn same_view(a: (f64, f64, f32), b: (f64, f64, f32)) -> bool {
    (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9 && (a.2 - b.2).abs() < 1e-6
}

#[test]
fn geometrycleanupstate_tells_whether_the_palette_is_open() {
    let (mut app, _) = app();
    let _ = app.dispatch_command("GEOMETRYCLEANUPSTATE");
    assert!(app
        .command_line
        .history_plain_text()
        .contains("GEOMETRYCLEANUPSTATE = 0 (read only)"));
    let _ = app.dispatch_command("GEOMETRYCLEANUPOPEN");
    let _ = app.dispatch_command("GEOMETRYCLEANUPSTATE");
    assert!(app
        .command_line
        .history_plain_text()
        .contains("GEOMETRYCLEANUPSTATE = 1 (read only)"));
}

#[test]
fn geometrycleanupstate_cannot_be_set() {
    let (mut app, _) = app();
    let _ = app.dispatch_command("SETVAR GEOMETRYCLEANUPSTATE 1");
    assert!(!app.palettes.geometry_cleanup.show);
    assert!(app
        .command_line
        .history_plain_text()
        .contains("(read only)"));
}

#[test]
fn geometrycleanupzoompan_is_on_at_first_and_takes_0_or_1() {
    let (mut app, _) = app();
    assert!(!app.palettes.geometry_cleanup.auto_zoom_off);
    let _ = app.dispatch_command("SETVAR GEOMETRYCLEANUPZOOMPAN 0");
    assert!(app.palettes.geometry_cleanup.auto_zoom_off);
    let _ = app.dispatch_command("SETVAR GEOMETRYCLEANUPZOOMPAN 2");
    assert!(app.palettes.geometry_cleanup.auto_zoom_off, "2 is refused");
    assert!(app
        .command_line
        .history_plain_text()
        .contains("Requires 0 or 1 only."));
    let _ = app.dispatch_command("SETVAR GEOMETRYCLEANUPZOOMPAN 1");
    assert!(!app.palettes.geometry_cleanup.auto_zoom_off);
}

#[test]
fn geometrycleanupzoompan_tells_its_value_and_takes_one_after_its_name() {
    let (mut app, _) = app();
    let _ = app.dispatch_command("GEOMETRYCLEANUPZOOMPAN");
    assert!(app
        .command_line
        .history_plain_text()
        .contains("GEOMETRYCLEANUPZOOMPAN <1>"));
    let _ = app.dispatch_command("GEOMETRYCLEANUPZOOMPAN 0");
    assert!(app.palettes.geometry_cleanup.auto_zoom_off);
    let _ = app.dispatch_command("GEOMETRYCLEANUPZOOMPAN");
    assert!(app
        .command_line
        .history_plain_text()
        .contains("GEOMETRYCLEANUPZOOMPAN <0>"));
}

#[test]
fn with_auto_zoom_off_a_pick_of_an_error_beside_the_view_zooms_to_it() {
    let (mut app, _) = app();
    markers_drawing(&mut app);
    // The view holds the x of each error, but not its y.
    app.handle_zoom_to_window(
        glam::DVec3::new(-100.0, 400.0, 0.0),
        glam::DVec3::new(120.0, 420.0, 0.0),
    );
    let _ = app.dispatch_command("SETVAR GEOMETRYCLEANUPZOOMPAN 0");
    let before = view_of(&app);
    let index = index_of(&app, ErrorType::Overshoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    assert!(!same_view(before, view_of(&app)));
}

#[test]
fn the_review_display_needs_no_new_scan() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let before = app.tabs[i].scene.epochs.geometry_epoch;
    let index = index_of(&app, ErrorType::Gap);
    // The handler alone: the update after it would scan a stale list again.
    let _ = app.on_geometry_cleanup(GeometryCleanupMsg::Pick(index));
    let epoch = app.tabs[i].scene.epochs.geometry_epoch;
    assert_ne!(epoch, before, "the review display moves the epoch");
    let scan = app.palettes.geometry_cleanup.scan.as_ref().expect("the scan");
    assert_eq!(scan.epoch, epoch, "the colours change, not the geometry");
}

#[test]
fn geometrycleanupzoompan_is_kept_in_the_user_profile() {
    let (mut app, _) = app();
    let _ = app.dispatch_command("SETVAR GEOMETRYCLEANUPZOOMPAN 0");
    let json = serde_json::to_string(&app.current_config()).unwrap();
    let loaded: crate::app::config::AppConfig = serde_json::from_str(&json).unwrap();
    assert!(!loaded.settings.geometry_cleanup_zoom_pan);
    let (mut other, _) = self::app();
    other.apply_config(loaded);
    assert!(other.palettes.geometry_cleanup.auto_zoom_off);
    let fresh: crate::app::config::AppConfig = serde_json::from_str("{}").unwrap();
    assert!(
        fresh.settings.geometry_cleanup_zoom_pan,
        "on in a new profile"
    );
}

#[test]
fn with_auto_zoom_off_a_pick_of_an_error_in_view_keeps_the_view_and_on_it_zooms() {
    let (mut app, _) = app();
    markers_drawing(&mut app);
    // The whole drawing is in view, so each error's window is too.
    app.handle_zoom_to_window(
        glam::DVec3::new(-200.0, -200.0, 0.0),
        glam::DVec3::new(200.0, 200.0, 0.0),
    );
    let _ = app.dispatch_command("SETVAR GEOMETRYCLEANUPZOOMPAN 0");
    let before = view_of(&app);
    let index = index_of(&app, ErrorType::Overshoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    assert!(same_view(before, view_of(&app)));
    assert_eq!(
        app.palettes.geometry_cleanup.picked,
        Some(index),
        "the error is picked"
    );
    let _ = app.dispatch_command("SETVAR GEOMETRYCLEANUPZOOMPAN 1");
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    assert!(!same_view(before, view_of(&app)), "Auto Zoom on zooms");
}

#[test]
fn with_auto_zoom_off_a_pick_of_an_error_out_of_view_zooms_to_it() {
    let (mut app, _) = app();
    markers_drawing(&mut app);
    // Only the overshoot at (10, 50) is in this window.
    app.handle_zoom_to_window(
        glam::DVec3::new(5.0, 45.0, 0.0),
        glam::DVec3::new(15.0, 55.0, 0.0),
    );
    let _ = app.dispatch_command("SETVAR GEOMETRYCLEANUPZOOMPAN 0");
    let before = view_of(&app);
    let index = index_of(&app, ErrorType::Undershoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    assert!(!same_view(before, view_of(&app)));
}

#[test]
fn a_pick_starts_review_mode_with_the_error_objects_bright() {
    let (mut app, i) = app();
    let objects = markers_drawing(&mut app);
    let [_, _, _, left, right] = objects;
    assert!(app.tabs[i].scene.highlights.count_display.is_none());
    let index = index_of(&app, ErrorType::Gap);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    assert!(app.palettes.geometry_cleanup.review && app.palettes.geometry_cleanup.review_shown);
    let display = app.tabs[i]
        .scene
        .highlights.count_display
        .as_ref()
        .expect("review display");
    let mut bright: Vec<Handle> = display.counted.iter().copied().collect();
    bright.sort_by_key(|h| h.value());
    assert_eq!(bright, vec![left, right]);
}

#[test]
fn the_review_display_follows_the_pick_after_a_repair() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let index = index_of(&app, ErrorType::Overshoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    cleanup_msg(&mut app, GeometryCleanupMsg::Fix(index, Fix::Trim));
    let picked = findings(&app)[app.palettes.geometry_cleanup.picked.expect("the next error")];
    let display = app.tabs[i]
        .scene
        .highlights.count_display
        .as_ref()
        .expect("review display");
    assert!(display.counted.contains(&picked.handle));
}

#[test]
fn geometryerrorreviewclose_ends_review_mode() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let index = index_of(&app, ErrorType::Gap);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    let _ = app.dispatch_command("GEOMETRYERRORREVIEWCLOSE");
    assert!(!app.palettes.geometry_cleanup.review && !app.palettes.geometry_cleanup.review_shown);
    assert!(app.tabs[i].scene.highlights.count_display.is_none());
    assert!(app.palettes.geometry_cleanup.show, "the palette stays open");
}

#[test]
fn the_review_toolbar_close_ends_review_mode() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let index = index_of(&app, ErrorType::Gap);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    cleanup_msg(&mut app, GeometryCleanupMsg::CloseReview);
    assert!(app.tabs[i].scene.highlights.count_display.is_none());
}

#[test]
fn closing_the_palette_ends_review_mode() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let index = index_of(&app, ErrorType::Gap);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    let _ = app.dispatch_command("GEOMETRYCLEANUPCLOSE");
    assert!(!app.palettes.geometry_cleanup.review);
    assert!(app.tabs[i].scene.highlights.count_display.is_none());
}

#[test]
fn a_new_selection_ends_review_mode() {
    let (mut app, i) = app();
    let objects = markers_drawing(&mut app);
    let index = index_of(&app, ErrorType::Gap);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    scan(&mut app, &objects);
    assert!(!app.palettes.geometry_cleanup.review);
    assert!(app.tabs[i].scene.highlights.count_display.is_none());
}

#[test]
fn review_mode_leaves_the_display_of_count_mode_alone() {
    let (mut app, i) = app();
    markers_drawing(&mut app);
    let index = index_of(&app, ErrorType::Gap);
    app.tabs[i].count = Some(Default::default());
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(index));
    assert!(!app.palettes.geometry_cleanup.review_shown);
    assert!(app.tabs[i].scene.highlights.count_display.is_none());
}

/// The scans of the drawing that `run` makes.
fn scans_in(app: &mut OpenCADStudio, run: impl FnOnce(&mut OpenCADStudio)) -> usize {
    let before = super::geometry_cleanup::SCANS.with(std::cell::Cell::get);
    run(app);
    super::geometry_cleanup::SCANS.with(std::cell::Cell::get) - before
}

#[test]
fn keep_and_restore_list_the_errors_again_with_no_scan() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let order: Vec<ErrorType> = findings(&app).iter().map(|f| f.kind).collect();
    let gap = index_of(&app, ErrorType::Gap);
    let n = scans_in(&mut app, |app| {
        cleanup_msg(app, GeometryCleanupMsg::Keep(gap));
    });
    assert_eq!(n, 0, "Keep");
    assert_eq!(kept(&app).len(), 1);
    assert!(findings(&app).iter().all(|f| f.kind != ErrorType::Gap));
    let n = scans_in(&mut app, |app| {
        cleanup_msg(app, GeometryCleanupMsg::Restore(0));
    });
    assert_eq!(n, 0, "Restore");
    let now: Vec<ErrorType> = findings(&app).iter().map(|f| f.kind).collect();
    assert_eq!(now, order, "a restored error is in its place again");
    let over = index_of(&app, ErrorType::Overshoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(over));
    let n = scans_in(&mut app, |app| {
        cleanup_msg(app, GeometryCleanupMsg::RestoreAll);
    });
    assert_eq!(n, 0, "Restore All");
    assert!(kept(&app).is_empty());
}

#[test]
fn restore_keeps_the_picked_error() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let gap = index_of(&app, ErrorType::Gap);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(gap));
    let under = index_of(&app, ErrorType::Undershoot);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(under));
    let picked_before = picked(&app).expect("picked");
    cleanup_msg(&mut app, GeometryCleanupMsg::Restore(0));
    let picked_after = picked(&app).expect("still picked");
    assert!(picked_after.same_error(&picked_before));
}

#[test]
fn keep_scans_again_when_a_scanned_object_changed() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    // The palette is closed, so the edit does not scan again by itself.
    scan(&mut app, &objects);
    shift(&mut app, objects[1], -50.0);
    let gap = index_of(&app, ErrorType::Gap);
    let n = scans_in(&mut app, |app| {
        cleanup_msg(app, GeometryCleanupMsg::Keep(gap));
    });
    assert_eq!(n, 1);
    assert!(
        findings(&app)
            .iter()
            .all(|f| f.kind != ErrorType::Overshoot),
        "the moved line is off the wall"
    );
}

#[test]
fn a_repair_on_a_current_scan_scans_once() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let n = scans_in(&mut app, |app| {
        fix(app, EndErrorKind::Overshoot, Fix::Trim);
    });
    assert_eq!(n, 1);
    assert!(findings(&app)
        .iter()
        .all(|f| f.kind != ErrorType::Overshoot));
}

#[test]
fn a_repair_after_a_scanned_object_changed_looks_the_error_up_again() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    // The wall moves 0.1 to the right: the line still overshoots it, by
    // 0.3, and is trimmed to where the wall is now.
    shift(&mut app, objects[0], 0.1);
    let undo = app.tabs[i].history.undo_stack.len();
    fix(&mut app, EndErrorKind::Overshoot, Fix::Trim);
    assert!(
        near(ends(&app, objects[1])[1], [10.1, 50.0]),
        "{:?}",
        ends(&app, objects[1])
    );
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo + 1);
}

#[test]
fn an_edit_of_an_object_that_was_not_scanned_does_not_scan_again() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let before = findings(&app);
    let n = scans_in(&mut app, |app| {
        // A new line near the gap, outside the scan.
        line(app, [-39.9, 3.0], [-39.9, -3.0]);
        app.refresh_geometry_cleanup_if_stale();
    });
    assert_eq!(n, 0);
    assert_eq!(findings(&app), before);
    let scan = app.palettes.geometry_cleanup.scan.as_ref().unwrap();
    assert_eq!(scan.epoch, app.tabs[i].scene.epochs.geometry_epoch);
}

#[test]
fn an_edit_of_a_scanned_object_scans_again() {
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let n = scans_in(&mut app, |app| {
        shift(app, objects[1], -50.0);
        app.refresh_geometry_cleanup_if_stale();
    });
    assert_eq!(n, 1);
}

#[test]
fn a_change_the_scene_cannot_name_scans_again() {
    let (mut app, i) = app();
    let objects = errors_drawing(&mut app);
    open_and_scan(&mut app, &objects);
    let n = scans_in(&mut app, |app| {
        app.tabs[i].scene.bump_geometry_no_blocks();
        app.refresh_geometry_cleanup_if_stale();
    });
    assert_eq!(n, 1);
}

/// Make every scan of `app` run as a background job.
fn in_background(app: &mut OpenCADStudio) {
    app.palettes.geometry_cleanup.background_always = true;
}

/// The message that the running scan job sends when it ends, worked out
/// here at once.
fn job_result(app: &OpenCADStudio) -> GeometryCleanupMsg {
    let job = app.palettes.geometry_cleanup.job.as_ref().expect("a scan job");
    let found = super::geometry_cleanup::scan_of(&job.input, &job.stop);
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
        super::geometry_cleanup::scan_of(&input, &stop).is_none(),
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
        context: super::GEOMETRY_CLEANUP_SCAN_TASK.to_string(),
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

/// The height that `element` takes in a list `width` wide.
fn laid_out_height(element: iced::Element<'_, Message>, width: f32) -> f32 {
    laid_out(element, width).0
}

/// The height that `element` takes in a list `width` wide, and the number
/// of its children.
fn laid_out(mut element: iced::Element<'_, Message>, width: f32) -> (f32, usize) {
    use iced::advanced::{layout, widget};
    let _one = crate::headless_ui_lock();
    let renderer = iced_test::futures::futures::executor::block_on(
        <iced::Renderer as iced_test::core::renderer::Headless>::new(
            iced_test::core::renderer::Settings::default(),
            std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
        ),
    )
    .expect("headless renderer");
    let mut tree = widget::Tree::new(element.as_widget());
    tree.diff(element.as_widget_mut());
    let limits = layout::Limits::new(iced::Size::ZERO, iced::Size::new(width, f32::INFINITY));
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    (node.size().height, node.children().len())
}

#[test]
fn each_line_of_the_list_is_as_tall_as_the_list_counts_it() {
    use crate::ui::window::geometry_cleanup::{line_view, Line};
    let (mut app, _) = app();
    let objects = errors_drawing(&mut app);
    scan(&mut app, &objects);
    let gap = index_of(&app, ErrorType::Gap);
    cleanup_msg(&mut app, GeometryCleanupMsg::Keep(gap));
    app.palettes.geometry_cleanup.kept_open = true;
    let palette = &app.palettes.geometry_cleanup;
    let scan = palette.scan.as_ref().unwrap();
    let error = (0..scan.findings.len())
        .find(|&n| scan.findings[n].kind == ErrorType::Overshoot)
        .unwrap();
    for line in [
        Line::Count,
        Line::NoErrors,
        Line::Type(ErrorType::Overshoot, 1),
        Line::Type(ErrorType::Gap, 1),
        Line::Error(error),
        Line::Kept,
        Line::RestoreAll,
        Line::KeptError(0),
    ] {
        let height = laid_out_height(line_view(palette, scan, line), 280.0);
        assert_eq!(height, line.height(), "{line:?}");
    }
}

/// A list of a count line and `errors` error rows.
fn long_list(errors: usize) -> Vec<crate::ui::window::geometry_cleanup::Line> {
    use crate::ui::window::geometry_cleanup::Line;
    std::iter::once(Line::Count)
        .chain((0..errors).map(Line::Error))
        .collect()
}

#[test]
fn only_the_lines_in_view_are_built() {
    use crate::ui::window::geometry_cleanup::shown_lines;
    let lines = long_list(5000);
    let total: f32 = lines.iter().map(|line| line.height()).sum();
    // 180 px of the list, 2000 rows down.
    let top = lines[..2001].iter().map(|line| line.height()).sum::<f32>();
    let shown = shown_lines(&lines, top, 180.0);
    assert!(shown.range.contains(&2001), "{shown:?}");
    assert!(shown.range.contains(&2010), "{shown:?}");
    assert!(
        shown.range.contains(&1995),
        "spare rows above the viewport: {shown:?}"
    );
    assert!(shown.range.len() < 40, "{shown:?}");
    let built: f32 = lines[shown.range.clone()].iter().map(|l| l.height()).sum();
    assert!((shown.above + built + shown.below - total).abs() < 0.01);
    let above: f32 = lines[..shown.range.start].iter().map(|l| l.height()).sum();
    assert!(
        (shown.above - above).abs() < 0.01,
        "the rows sit where the whole list puts them"
    );
}

#[test]
fn an_offset_past_the_end_of_a_shorter_list_shows_its_end() {
    use crate::ui::window::geometry_cleanup::shown_lines;
    let lines = long_list(300);
    let shown = shown_lines(&lines, 1.0e6, 180.0);
    assert_eq!(shown.range.end, lines.len());
    assert!(shown.range.start > 0);
    assert_eq!(shown.below, 0.0);
}

#[test]
fn a_list_that_has_not_reported_its_height_builds_a_screenful() {
    use crate::ui::window::geometry_cleanup::shown_lines;
    let lines = long_list(5000);
    let shown = shown_lines(&lines, 0.0, 0.0);
    assert_eq!(shown.range.start, 0);
    assert!((50..200).contains(&shown.range.len()), "{shown:?}");
}

#[test]
fn a_short_list_is_built_whole() {
    use crate::ui::window::geometry_cleanup::shown_lines;
    let lines = long_list(4);
    let shown = shown_lines(&lines, 0.0, 400.0);
    assert_eq!(shown.range, 0..lines.len());
    assert_eq!((shown.above, shown.below), (0.0, 0.0));
}

#[test]
fn the_list_is_as_tall_as_all_its_lines_and_builds_only_those_in_view() {
    use crate::ui::window::geometry_cleanup::{lines, list_view};
    let (mut app, _) = app();
    // 300 gaps, 200 apart, at 17.3°.
    let (sin, cos) = 17.3f64.to_radians().sin_cos();
    let mut objects = Vec::new();
    for k in 0..300 {
        let (x, y) = (k as f64 * 200.0 + 0.31, 0.17);
        let at = |t: f64| [x + cos * t, y + sin * t];
        objects.push(line(&mut app, at(0.0), at(10.0)));
        objects.push(line(&mut app, at(10.05), at(20.05)));
    }
    scan(&mut app, &objects);
    assert_eq!(findings(&app).len(), 300);
    cleanup_msg(
        &mut app,
        GeometryCleanupMsg::Scrolled {
            offset: 2000.0,
            height: 300.0,
        },
    );
    let palette = &app.palettes.geometry_cleanup;
    let scan = palette.scan.as_ref().unwrap();
    let total: f32 = lines(palette, scan).iter().map(|line| line.height()).sum();
    let (height, children) = laid_out(list_view(palette, scan), 280.0);
    assert!((height - total).abs() < 0.5, "{height} for {total}");
    assert!(children < 50, "{children} children built");
}

/// TRIM cuts at the outline of a block, and at a block nested in a block.
#[test]
fn trim_cuts_at_a_block_and_at_a_block_inside_a_block() {
    use crate::command::{result::DocumentEdit, CmdResult};
    use document::entities::Insert;
    for name in ["FRAME", "OUTER"] {
        let (mut app, i) = app();
        let document = &mut app.tabs[i].scene.session.document;
        let mut define = |name: &str, mut content: EntityType| {
            let mut record = document::tables::BlockRecord::new(name);
            record.handle = document.allocate_handle();
            content.common_mut().owner_handle = record.handle;
            document.block_records.add(record).unwrap();
            document.add_entity(content).unwrap();
        };
        let edge = Line::from_points(Vector3::new(50.0, 0.0, 0.0), Vector3::new(50.0, 10.0, 0.0));
        define("FRAME", EntityType::Line(edge));
        define("OUTER", EntityType::Insert(Box::new(Insert::new("FRAME", Vector3::ZERO))));
        let insert = add(&mut app, EntityType::Insert(Box::new(Insert::new(name, Vector3::ZERO))));
        let target = line(&mut app, [40.0, 5.0], [55.0, 5.0]);
        // Picked first, the block is the cutting edge in either TRIMMODE.
        app.tabs[i].scene.select_entity(insert, false);
        let _ = app.dispatch_command("TRIM");
        let cmd = app.tabs[i].active_cmd.as_mut().expect("TRIM runs");
        let result = cmd.on_entity_pick(target, glam::DVec3::new(53.0, 5.0, 0.0));
        let CmdResult::Edit(DocumentEdit::ReplaceEntity(_, kept)) = result else {
            panic!("{name}: the line was not cut");
        };
        let [EntityType::Line(line)] = kept.as_slice() else {
            panic!("{name}: {} pieces left", kept.len());
        };
        assert!((line.start.x - 40.0).abs() < 1e-9, "{name}: {:?}", line.start);
        assert!((line.end.x - 50.0).abs() < 1e-9, "{name}: {:?}", line.end);
    }
}
