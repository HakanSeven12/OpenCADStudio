use super::*;

use super::*;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::PaneMsg;
use crate::ui::messages::SnapMsg;
use crate::ui::command_line::CommandLineMsg;

#[test]
fn discrete_snap_preview_is_rate_limited_to_60_hz() {
    let last = Instant::now();
    let dwell = crate::app::SnapDwell {
        last_move_at: last,
        last_preview_snap_at: last,
        preview_snap_interval: crate::app::SnapDwell::sample_interval(std::time::Duration::ZERO),
        point: Point::new(0.0, 0.0),
        tab: 0,
        preview_dirty: false,
        snap_resolved: false,
        full_snap_due: last,
    };
    assert!(!dwell.discrete_preview_due_at(last + std::time::Duration::from_millis(15)));
    assert!(dwell.discrete_preview_due_at(last + std::time::Duration::from_millis(16)));
}

#[test]
fn slow_discrete_snap_samples_leave_time_for_visual_updates() {
    use std::time::Duration;
    assert_eq!(crate::app::SnapDwell::sample_interval(Duration::from_millis(2)), Duration::from_millis(16));
    assert_eq!(crate::app::SnapDwell::sample_interval(Duration::from_millis(25)), Duration::from_millis(50));
    assert_eq!(crate::app::SnapDwell::sample_interval(Duration::from_secs(1)), Duration::from_millis(200));
}

fn drawing_app(command: &str) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.tabs[app.active_tab]
        .scene
        .selection
        .borrow_mut()
        .view
        .vp_size = (800.0, 600.0);
    app.snapper.snap_enabled = false;
    app.snapper.snap3d_enabled = false;
    app.snapper.grid_snap_on = false;
    app.snapper.otrack_enabled = false;
    app.drafting_settings.ortho_mode = false;
    app.prefs.polar = false;
    app.prefs.dynamic_ucs = false;
    let _ = app.run_command_line(command);
    assert!(app.tabs[app.active_tab].active_cmd.is_some(), "{command}");
    app
}

/// Sends one pointer move. A pass that took `MOVE_COALESCE_FROM_MS` or
/// more (common on a loaded CI runner) arms the coalescing gate, which
/// would withhold the next move; these tests are about what each move
/// does, not about the gate, whose own tests arm it explicitly.
fn move_to(app: &mut OpenCADStudio, at: Point) {
    app.pointer_pulses.move_pass_due = None;
    let _ = app.update(Message::Viewport(ViewportMsg::Move(at)));
}

fn screen(app: &OpenCADStudio, point: glam::DVec3) -> Point {
    let p = app.tabs[app.active_tab]
        .scene
        .view_state.camera
        .borrow()
        .project(
            point,
            iced::Rectangle::with_size(iced::Size::new(800.0, 600.0)),
        )
        .unwrap();
    Point::new(p.x, p.y)
}

#[test]
fn point_modifier_mouse_moves_keep_the_parent_live_on_full_and_fast_paths() {
    use crate::command::StepInput;
    for from in [false, true] {
        let mut app = drawing_app("LINE");
        let i = app.active_tab;
        let _ = app.feed_command(StepInput::Point(glam::DVec3::ZERO));
        if from {
            app.start_from_modifier(i);
        } else {
            app.start_mtp_modifier(i);
        }
        for second_step in [false, true] {
            if second_step {
                let _ = app.feed_command(StepInput::Point(glam::DVec3::new(3.0, 7.0, 0.0)));
            }
            // No pending dwell takes the full path; the next move takes the fast path.
            app.snap_ui.snap_dwell = None;
            for target in [
                glam::DVec3::new(10.0, 20.0, 0.0),
                glam::DVec3::new(25.0, 30.0, 0.0),
            ] {
                let at = screen(&app, target);
                move_to(&mut app, at);
                let cursor = app.tabs[i].last_cursor_world;
                let expected = app.tabs[i]
                    .suspended_cmd
                    .as_mut()
                    .unwrap()
                    .on_preview_wires(cursor);
                let actual = &app.tabs[i].scene.previews.preview_wires;
                assert!(!expected.is_empty());
                assert_eq!(actual.first().unwrap().points, expected[0].points);
                assert_eq!(
                    actual.len(),
                    1 + if second_step {
                        if from {
                            1
                        } else {
                            2
                        }
                    } else {
                        0
                    }
                );
            }
        }
    }
}

#[test]
fn otrack_rapid_moves_defer_and_stationary_ticks_acquire_once() {
    use crate::snap::SnapType;
    use document::{entities::Line, types::Vector3, EntityType};
    let mut app = drawing_app("LINE");
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(40.0, 30.0, 0.0),
            Vector3::new(80.0, 30.0, 0.0),
        )));
    app.snapper.snap_enabled = true;
    app.snapper.enabled.clear();
    app.snapper.enabled.insert(SnapType::Endpoint);
    app.snapper.otrack_enabled = true;
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let _ = app.run_command_line("ZOOM EXTENTS");
    let _ = app.run_command_line("LINE");
    let at = screen(&app, glam::DVec3::new(40.0, 30.0, 0.0));
    assert!((0.0..800.0).contains(&at.x) && (0.0..600.0).contains(&at.y));
    move_to(&mut app, at);
    move_to(&mut app, at);
    assert!(
        !app.snap_ui.snap_dwell.as_ref().unwrap().snap_resolved,
        "OTRACK must not bypass the movement throttle"
    );
    assert!(app.snapper.tracking_points.is_empty());

    // Model frame ticks and elapsed dwell without sleeping.
    for _ in 0..6 {
        app.snap_ui.snap_dwell.as_mut().unwrap().last_move_at =
            Instant::now() - std::time::Duration::from_millis(100);
        if app.snapper.dwell_since.is_some() {
            app.snapper.dwell_since = Some(Instant::now() - std::time::Duration::from_millis(300));
        }
        let _ = app.update(Message::Snap(SnapMsg::DwellTick));
        assert!(
            app.tabs[i].snap_result.is_some(),
            "settled endpoint must snap"
        );
    }
    assert_eq!(app.snapper.tracking_points.len(), 1);
    assert!((app.snapper.tracking_points[0] - glam::DVec3::new(40.0, 30.0, 0.0)).length() < 0.001);
    assert!(
        app.snap_ui.snap_dwell.as_ref().unwrap().snap_resolved,
        "acquired dwell must stop scheduling full snap passes"
    );
    let _ = app.update(Message::Snap(SnapMsg::DwellTick));
    assert_eq!(
        app.snapper.tracking_points.len(),
        1,
        "must not toggle twice"
    );
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
    assert!((app.point_input.last_point.unwrap() - glam::DVec3::new(40.0, 30.0, 0.0)).length() < 0.001);
}

fn crossing_line_app() -> OpenCADStudio {
    use crate::snap::SnapType;
    use document::{entities::Line, types::Vector3, EntityType};

    let mut app = drawing_app("LINE");
    let tab = app.active_tab;
    for (a, b) in [
        (Vector3::new(-20.0, 0.0, 0.0), Vector3::new(20.0, 0.0, 0.0)),
        (Vector3::new(0.0, -20.0, 0.0), Vector3::new(0.0, 20.0, 0.0)),
    ] {
        app.tabs[tab].scene.add_entity(EntityType::Line(Line::from_points(a, b)));
    }
    app.snapper.snap_enabled = true;
    app.snapper.enabled = [SnapType::Endpoint, SnapType::Intersection]
        .into_iter()
        .collect();
    app
}

#[test]
fn moving_line_previews_intersection_without_waiting_for_dwell() {
    use crate::snap::SnapType;

    let mut app = crossing_line_app();
    let tab = app.active_tab;
    let crossing = screen(&app, glam::DVec3::ZERO);
    let clear = app.snapper.osnap_radius_px * 2.0;
    let outside = Point::new(crossing.x + clear, crossing.y + clear);
    let sampled_move = |app: &mut OpenCADStudio, at| {
        app.snap_ui.snap_dwell.as_mut().unwrap().last_preview_snap_at =
            Instant::now() - std::time::Duration::from_millis(250);
        move_to(app, at);
        assert!(!app.snap_ui.snap_dwell.as_ref().unwrap().snap_resolved);
        app.tabs[tab].snap_result
    };

    move_to(&mut app, outside);
    assert!(app.tabs[tab].snap_result.is_none());
    for dx in [3.0, 4.0, 3.0] {
        let hit = sampled_move(&mut app, Point::new(crossing.x + dx, crossing.y + 3.0))
            .expect("the moving preview must acquire and keep the crossing");
        assert_eq!(hit.snap_type, SnapType::Intersection);
        assert!(hit.world.length() < 1e-6);
    }
    assert!(sampled_move(&mut app, outside).is_none());
}

#[test]
fn intersection_preview_keeps_canvas_position_between_split_pane_samples() {
    use crate::snap::SnapType;
    use iced::widget::pane_grid::{Axis, Configuration};

    let mut app = crossing_line_app();
    let tab = app.active_tab;
    let scene = &mut app.tabs[tab].scene;
    scene.set_model_panes(Configuration::Split {
        axis: Axis::Vertical,
        ratio: 0.5,
        a: Box::new(Configuration::Pane(0)),
        b: Box::new(Configuration::Pane(1)),
    });
    scene.sync_tiles_from_panes(800.0, 600.0);
    let right = scene.view_state.model_tiles.borrow().iter()
        .position(|tile| tile.rect.x > 0.0).unwrap();
    app.focus_model_pane(right);
    let scene = &app.tabs[tab].scene;
    let tile = scene.active_model_tile_bounds(800.0, 600.0);
    let local = scene.view_state.camera.borrow()
        .project(glam::DVec3::ZERO, iced::Rectangle::with_size(tile.size()))
        .unwrap();
    let crossing = Point::new(local.x + tile.x, local.y + tile.y);

    move_to(&mut app, Point::new(crossing.x + 3.0, crossing.y + 3.0));
    let full = app.tabs[tab].snap_result.unwrap();
    assert_eq!(full.snap_type, SnapType::Intersection);
    assert!((full.screen.x - crossing.x).abs() < 0.01);
    assert!((full.screen.y - crossing.y).abs() < 0.01);

    let dwell = app.snap_ui.snap_dwell.as_mut().unwrap();
    dwell.last_preview_snap_at = Instant::now() + std::time::Duration::from_secs(1);
    move_to(&mut app, Point::new(crossing.x + 4.0, crossing.y + 3.0));
    let held = app.tabs[tab].snap_result.unwrap();
    assert_eq!(held.screen, full.screen);
    assert_eq!(held.world, full.world);

    let outside = Point::new(crossing.x + app.snapper.osnap_radius_px * 2.0, crossing.y);
    move_to(&mut app, outside);
    assert!(app.tabs[tab].snap_result.is_none());

    app.snap_ui.snap_dwell = None;
    move_to(&mut app, crossing);
    assert!(app.tabs[tab].snap_result.is_some());
    app.focus_model_pane(1 - right);
    assert!(app.tabs[tab].snap_result.is_none());
    assert!(app.snap_ui.snap_dwell.is_none());
}

#[test]
fn dynamic_ucs_point_command_uses_the_exact_button_position() {
    let mut app = drawing_app("LINE");
    app.prefs.dynamic_ucs = true;
    let target = glam::DVec3::new(40.0, 30.0, 0.0);
    let at = screen(&app, target);

    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));

    assert!((app.point_input.last_point.unwrap() - target).length() < 0.001);
    assert!(app.prefs.dynamic_ucs);
    assert!(app.tabs[app.active_tab].active_cmd.is_some());
}

#[test]
fn dynamic_ucs_aligns_drawing_commands_but_not_move_or_copy() {
    for (command, aligns) in [("LINE", true), ("MOVE", false), ("COPY", false)] {
        let mut app = drawing_app("LINE");
        let _ = app.run_command_line("CANCEL");
        app.tabs[app.active_tab].active_cmd = None;
        assert_eq!(
            app.automation_op(r#"{"op":"run","cmd":"BOX -50,-50,0 50,50 10"}"#)["ok"],
            true
        );
        app.tabs[app.active_tab].scene.select_all_visible();
        let _ = app.run_command_line(command);
        assert_eq!(
            app.tabs[app.active_tab]
                .active_cmd
                .as_ref()
                .map(|c| c.name()),
            Some(command)
        );
        app.prefs.dynamic_ucs = true;
        let at = screen(&app, glam::DVec3::new(0.0, 0.0, 10.0));
        app.tabs[app.active_tab]
            .scene
            .selection
            .borrow_mut()
            .input
            .last_move_pos = Some(at);

        let picked = app.apply_dynamic_ucs(None);

        assert_eq!(picked.is_some(), aligns, "{command}");
        assert_eq!(
            app.tabs[app.active_tab].active_ucs.is_some(),
            aligns,
            "{command}"
        );
    }
}

#[test]
fn ortho_in_a_3d_view_runs_up_the_z_axis_and_keeps_that_level() {
    let mut app = drawing_app("LINE");
    let _ = app.apply_view_preset("SWISO");
    app.drafting_settings.ortho_mode = true;
    let click = |app: &mut OpenCADStudio, aim: glam::DVec3| {
        let at = screen(app, aim);
        move_to(app, at);
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        app.point_input.last_point.unwrap()
    };
    let start = click(&mut app, glam::DVec3::ZERO);
    // Straight up: exactly on the axis, as high as the cursor shows.
    let up = click(&mut app, glam::DVec3::new(0.5, 0.0, 50.0));
    assert!(
        (up - start).truncate().length() < 1e-9,
        "{start:?} -> {up:?}"
    );
    assert!((up.z - 50.0).abs() < 0.5, "{up:?}");
    // Then along X at that level, not back down to the ground plane.
    let across = click(&mut app, glam::DVec3::new(30.0, 0.5, up.z));
    assert!((across.y - up.y).abs() < 1e-9, "{across:?}");
    assert!((across.z - up.z).abs() < 1e-6, "{across:?}");
    assert!((across.x - 30.0).abs() < 0.5, "{across:?}");
}

/// #4230: with ORTHO on, the dimension line went where the cursor is only
/// while the cursor was further below the second extension-line origin than
/// across from it. Once it was further across, ORTHO drew the point back onto
/// the horizontal through that origin, and the dimension line sat on the edge
/// it measures. The origins are still drafted with ORTHO.
#[test]
fn ortho_leaves_the_dimension_line_where_the_cursor_is() {
    for command in ["DIMLINEAR", "DIMALIGNED"] {
        let mut app = drawing_app(command);
        app.drafting_settings.ortho_mode = true;
        let click = |app: &mut OpenCADStudio, aim: glam::DVec3| {
            let at = screen(app, aim);
            move_to(app, at);
            let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
            let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
            app.point_input.last_point.unwrap()
        };
        let first = click(&mut app, glam::DVec3::ZERO);
        let second = click(&mut app, glam::DVec3::new(100.0, 3.0, 0.0));
        assert!(
            (second.y - first.y).abs() < 1e-9,
            "{command}: the second origin is drafted: {second:?}"
        );
        let i = app.active_tab;
        for aim in [glam::DVec3::new(90.0, -30.0, 0.0), glam::DVec3::new(40.0, -20.0, 0.0)] {
            let at = screen(&app, aim);
            move_to(&mut app, at);
            let cursor = app.tabs[i].last_cursor_world;
            assert!((cursor.y - aim.y).abs() < 0.5, "{command}: {aim:?} -> {cursor:?}");
        }
        let _ = click(&mut app, glam::DVec3::new(40.0, -20.0, 0.0));
        let lines: Vec<f64> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Dimension(dimension) => Some(dimension.base().definition_point.y),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 1, "{command}: {lines:?}");
        assert!(
            (lines[0] + 20.0).abs() < 0.5,
            "{command}: the dimension line is at y = -20: {lines:?}"
        );
    }
}

#[test]
fn rapid_drawing_zigzag_uses_button_positions_without_hover_or_duplicate_release() {
    for command in ["LINE", "PLINE"] {
        for pane in [false, true] {
            let mut app = drawing_app(command);
            for (x, y) in [(40.0, 30.0), (80.0, 60.0), (120.0, 30.0), (160.0, 60.0)] {
                let target = glam::DVec3::new(x, y, 0.0);
                let old = screen(&app, target + glam::DVec3::new(-15.0, 10.0, 0.0));
                move_to(&mut app, old);
                let at = screen(&app, target);
                let _ = app.update(if pane {
                    Message::Pane(PaneMsg::PressAt(0, at))
                } else {
                    Message::Viewport(ViewportMsg::LeftPressAt(at))
                });
                assert!(
                    (app.point_input.last_point.unwrap() - target).length() < 0.001,
                    "{command} pane={pane}: {:?} != {target:?}",
                    app.point_input.last_point
                );
                assert!(
                    app.snap_ui.snap_dwell
                        .as_ref()
                        .is_some_and(|dwell| dwell.snap_resolved),
                    "{command} pane={pane}: accepted click should leave the snap gate resolved"
                );
                let after_press = app.point_input.last_point;
                move_to(&mut app, old);
                let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
                assert_eq!(app.point_input.last_point, after_press);
            }
            let _ = app.feed_command(crate::command::StepInput::Enter);
            let entities: Vec<_> = app.tabs[app.active_tab].scene.session.document.entities().collect();
            assert_eq!(entities.len(), if command == "LINE" { 3 } else { 1 });
        }
    }
}

#[test]
fn drawing_preview_and_dynamic_input_follow_the_owed_pointer_before_the_snap_pass() {
    for command in ["LINE", "PLINE"] {
        let mut app = drawing_app(command);
        let i = app.active_tab;
        let first = screen(&app, glam::DVec3::new(40.0, 30.0, 0.0));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(first)));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        let initial = screen(&app, glam::DVec3::new(50.0, 40.0, 0.0));
        move_to(&mut app, initial);
        let _ = app.on_snap_dwell_tick();
        assert!(!app.tabs[i].scene.previews.preview_wires.is_empty(), "{command}");
        let previous = app.tabs[i].scene.previews.preview_wires[0].points.clone();
        let latest = screen(&app, glam::DVec3::new(90.0, 60.0, 0.0));
        app.pointer_pulses.move_pass_due = Some(Instant::now() + std::time::Duration::from_secs(10));
        let _ = app.on_pointer_move_coalesced(latest);
        assert_eq!(app.tabs[i].last_cursor_screen, latest, "{command}");
        assert_eq!(app.pointer_pulses.move_owed, Some((latest, i)));
        assert_eq!(app.tabs[i].scene.previews.preview_wires[0].points, previous);
        let _ = app.update(Message::Snap(SnapMsg::DwellTick));
        assert_eq!(app.pointer_pulses.move_owed, Some((latest, i)), "snap tick must keep the move owed");
        assert_ne!(app.tabs[i].scene.previews.preview_wires[0].points, previous, "{command}");
        assert!(!app.snap_ui.snap_dwell.as_ref().unwrap().preview_dirty);
        assert_eq!(app.tabs[i].last_cursor_screen, latest);
        let _ = app.flush_owed_pointer_move(&Message::Viewport(ViewportMsg::LeftPress));
        assert!(app.pointer_pulses.move_owed.is_none());
        assert_eq!(app.tabs[i].last_cursor_screen, latest);
    }
}

#[test]
fn rapid_drawing_preview_coalesces_moves_and_flushes_latest_position() {
    for command in ["LINE", "PLINE", "RECTANG", "CIRCLE"] {
        let mut app = drawing_app(command);
        let at = screen(&app, glam::DVec3::new(40.0, 30.0, 0.0));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
        let at = screen(&app, glam::DVec3::new(50.0, 40.0, 0.0));
        move_to(&mut app, at);
        let i = app.active_tab;
        app.snap_ui.snap_dwell.as_mut().unwrap().last_move_at = Instant::now();
        let _ = app.on_snap_dwell_tick();
        assert!(!app.tabs[i].scene.previews.preview_wires.is_empty(), "{command}");
        let before = app.tabs[i].scene.previews.preview_wires[0].points.clone();
        for x in 60..90 {
            let at = screen(&app, glam::DVec3::new(f64::from(x), 55.0, 0.0));
            move_to(&mut app, at);
        }
        assert_eq!(
            app.tabs[i].scene.previews.preview_wires[0].points, before,
            "{command}"
        );
        assert!(app.snap_ui.snap_dwell.as_ref().unwrap().preview_dirty);
        let latest = app.tabs[i].last_cursor_world;
        app.snap_ui.snap_dwell.as_mut().unwrap().last_move_at = Instant::now();
        let _ = app.on_snap_dwell_tick();
        assert!(!app.snap_ui.snap_dwell.as_ref().unwrap().preview_dirty);
        assert_ne!(
            app.tabs[i].scene.previews.preview_wires[0].points, before,
            "{command}"
        );
        assert_eq!(app.tabs[i].last_cursor_world, latest);
        // Expire without sleeping: the full pass must finish in this
        // update, not emit an old ViewportMove for the daemon to replay.
        app.snap_ui.snap_dwell.as_mut().unwrap().last_move_at =
            Instant::now() - std::time::Duration::from_millis(100);
        let _ = app.on_snap_dwell_tick();
        assert!(app.snap_ui.snap_dwell.as_ref().unwrap().snap_resolved);
        assert!((app.tabs[i].last_cursor_world - latest).length() < 0.001);
        let resolved_point = app.tabs[i].last_cursor_world;
        let _ = app.on_snap_dwell_tick();
        assert!(app.snap_ui.snap_dwell.as_ref().unwrap().snap_resolved);
        assert_eq!(app.tabs[i].last_cursor_world, resolved_point);
    }
}

/// A drawing command's live preview keeps the colour of the object it
/// makes on both passes that redraw it while the pointer moves: the
/// per-frame refresh between moves must not put back the preview cyan
/// that the full pointer-move pass replaced, or the preview flickers.
#[test]
fn drawing_preview_keeps_the_new_object_colour_on_full_and_fast_passes() {
    use crate::scene::WireModel;
    for command in ["LINE", "PLINE", "ARC", "CIRCLE", "XLINE", "SPLINE"] {
        let mut app = drawing_app(command);
        let i = app.active_tab;
        let want = app
            .creation_preview_color(i)
            .unwrap_or_else(|| panic!("{command} draws a new object"));
        assert_ne!(want, WireModel::CYAN, "{command}");
        let colours = |app: &OpenCADStudio| -> Vec<[f32; 4]> {
            app.tabs[i]
                .scene
                .previews.preview_wires
                .iter()
                .map(|wire| wire.color)
                .collect()
        };
        let at = screen(&app, glam::DVec3::new(40.0, 30.0, 0.0));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
        for (step, x) in [70.0, 75.0, 80.0, 85.0].into_iter().enumerate() {
            let at = screen(&app, glam::DVec3::new(x, 50.0, 0.0));
            move_to(&mut app, at);
            // The pointer is still moving: the frame tick rebuilds only
            // the command preview.
            let dwell = app.snap_ui.snap_dwell.as_mut().unwrap();
            assert!(dwell.preview_dirty, "{command} step {step}");
            dwell.last_move_at = Instant::now();
            dwell.full_snap_due = Instant::now() + std::time::Duration::from_secs(60);
            let _ = app.on_snap_dwell_tick();
            let fast = colours(&app);
            assert!(!fast.is_empty(), "{command} step {step}: fast pass");
            assert!(
                fast.contains(&want) && !fast.contains(&WireModel::CYAN),
                "{command} step {step}: fast pass drew {fast:?}, want {want:?}"
            );
            // The pointer settles: the full pointer-move pass runs.
            app.snap_ui.snap_dwell.as_mut().unwrap().last_move_at =
                Instant::now() - std::time::Duration::from_millis(100);
            let _ = app.on_snap_dwell_tick();
            let full = colours(&app);
            assert!(!full.is_empty(), "{command} step {step}: full pass");
            assert!(
                full.contains(&want) && !full.contains(&WireModel::CYAN),
                "{command} step {step}: full pass drew {full:?}, want {want:?}"
            );
        }
    }
}

/// The interaction index is built from the hover dwell, which does not
/// run while a command is active. A command's snaps and picks query that
/// index too: once an edit (a LAYOFF pick) replaced the wire set, every
/// move and click of the command scanned the whole drawing until the
/// command ended. A move during a command asks for the index itself.
#[test]
fn a_move_during_a_command_asks_for_the_interaction_index() {
    use crate::modules::draw::select::SelectObjectsCommand;
    use document::{entities::Line, types::Vector3, EntityType};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    // More wires than the index threshold, so the drawing wants one.
    for k in 0..5_000 {
        let y = k as f64 * 0.01;
        app.tabs[i]
            .scene
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::new(0.0, y, 0.0),
                Vector3::new(10.0, y, 0.0),
            )));
    }
    app.tabs[i].active_cmd = Some(Box::new(SelectObjectsCommand::new("LAYOFF")));
    assert!(app.interaction_index.active_interaction_index.is_none());

    let _ = app.on_viewport_move(iced::Point::new(400.0, 300.0));
    assert!(
        app.interaction_index.active_interaction_index.is_some(),
        "a move during a command should start the interaction index build"
    );
}

#[test]
fn layoff_instant_hides_layers_with_successive_viewport_clicks() {
    use crate::command::StepInput;
    use document::{entities::Line, types::Vector3, EntityType};

    let mut app = drawing_app("LINE");
    let _ = app.feed_command(StepInput::Escape);
    let _ = app.run_command_line("-LAYER NEW WALLS");
    let _ = app.run_command_line("-LAYER NEW DIMS");
    let i = app.active_tab;
    for (layer, y) in [("WALLS", 30.0), ("DIMS", 70.0)] {
        let mut line = Line::from_points(
            Vector3::new(40.0, y, 0.0),
            Vector3::new(80.0, y, 0.0),
        );
        line.common.layer = layer.to_string();
        app.tabs[i].scene.add_entity(EntityType::Line(line));
    }
    app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(35.0, 25.0, 0.0),
        glam::DVec3::new(85.0, 75.0, 0.0),
        800.0 / 600.0,
    );
    let _ = app.run_command_line("LAYOFF MODE INSTANT");
    assert!(app.prefs.layoff_instant);
    assert!(app.tabs[i].active_cmd.as_ref().unwrap().needs_entity_pick());
    for (layer, y) in [("WALLS", 30.0), ("DIMS", 70.0)] {
        let tile = app.tabs[i].scene.active_model_tile_bounds(800.0, 600.0);
        let point = app.tabs[i].scene.view_state.camera.borrow()
            .project(
                glam::DVec3::new(60.0, y, 0.0),
                iced::Rectangle::with_size(iced::Size::new(tile.width, tile.height)),
            )
            .unwrap();
        let at = Point::new(tile.x + point.x, tile.y + point.y);
        move_to(&mut app, at);
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        assert!(
            app.tabs[i].scene.session.document.layers.get(layer).unwrap().flags.off,
            "click at {at:?} should turn off {layer}",
        );
        assert!(app.tabs[i].active_cmd.is_some());
    }
    let _ = app.feed_command(StepInput::Escape);
    assert!(app.tabs[i].active_cmd.is_none());
    assert!(app.tabs[i].scene.session.document.layers.get("WALLS").unwrap().flags.off);
    assert!(app.tabs[i].scene.session.document.layers.get("DIMS").unwrap().flags.off);
}

/// A click on a part of a block reference turns off the layer that shows that
/// part: its own, or for a part on layer 0 the layer of the nearest reference
/// around it that is not on 0. The next click on the same reference goes on
/// with the next part.
#[test]
fn layoff_instant_turns_off_the_layer_that_shows_the_clicked_block_part() {
    use crate::command::StepInput;
    use document::{
        entities::{Insert, Line},
        tables::BlockRecord,
        types::Vector3,
        EntityType, Handle,
    };

    let layers = ["HOLDER", "WALLS", "DIMS", "INNER"];
    let mut app = drawing_app("LINE");
    let _ = app.feed_command(StepInput::Escape);
    for name in layers {
        let _ = app.run_command_line(&format!("-LAYER NEW {name}"));
    }
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    let mut blocks = Vec::new();
    for name in ["Outer", "Nested"] {
        let mut block = BlockRecord::new(name);
        block.handle = document.allocate_handle();
        blocks.push(block.handle);
        document.block_records.add(block).unwrap();
    }
    let mut add = |owner: Handle, layer: &str, y: f64| {
        let mut line = Line::from_points(Vector3::new(40.0, y, 0.0), Vector3::new(80.0, y, 0.0));
        line.common.layer = layer.to_string();
        line.common.owner_handle = owner;
        document.add_entity(EntityType::Line(line)).unwrap();
    };
    add(blocks[0], "0", 30.0);
    add(blocks[0], "WALLS", 40.0);
    add(blocks[0], "DIMS", 50.0);
    add(blocks[1], "0", 60.0);
    let mut nested = Insert::new("Nested", Vector3::ZERO);
    nested.common.layer = "INNER".into();
    nested.common.owner_handle = blocks[0];
    document.add_entity(EntityType::Insert(Box::new(nested))).unwrap();
    let mut outer = Insert::new("Outer", Vector3::ZERO);
    outer.common.layer = "HOLDER".into();
    let outer = app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(outer)));
    app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow_mut()
        .fit_to_bounds_f64(
            glam::DVec3::new(35.0, 25.0, 0.0),
            glam::DVec3::new(85.0, 65.0, 0.0),
            800.0 / 600.0,
        );

    let _ = app.run_command_line("LAYOFF MODE INSTANT");
    let mut want = Vec::new();
    for (y, layer) in [
        (30.0, "HOLDER"),
        (40.0, "WALLS"),
        (60.0, "INNER"),
        (50.0, "DIMS"),
    ] {
        let tile = app.tabs[i].scene.active_model_tile_bounds(800.0, 600.0);
        let point = app.tabs[i]
            .scene
            .view_state
            .camera
            .borrow()
            .project(
                glam::DVec3::new(60.0, y, 0.0),
                iced::Rectangle::with_size(iced::Size::new(tile.width, tile.height)),
            )
            .unwrap();
        let at = Point::new(tile.x + point.x, tile.y + point.y);
        move_to(&mut app, at);
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        want.push(layer);
        let off: Vec<_> = layers
            .into_iter()
            .filter(|name| {
                app.tabs[i]
                    .scene
                    .session
                    .document
                    .layers
                    .get(name)
                    .unwrap()
                    .flags
                    .off
            })
            .collect();
        assert_eq!(
            off.len(),
            want.len(),
            "the click at y {y} turned off {off:?}"
        );
        assert!(want.iter().all(|name| off.contains(name)), "y {y}: {off:?}");
        assert!(
            !app.tabs[i]
                .scene
                .session
                .document
                .layers
                .get("0")
                .unwrap()
                .flags
                .off
        );
    }

    // Named by its handle the reference stands for itself, and its layer is
    // off already: the prompt says so and stays.
    let _ = app.feed_command(StepInput::EntityPick(outer, glam::DVec3::ZERO));
    assert!(app.command_line.history.iter().any(|entry| entry
        .text
        .contains("The layer of that object is already off.")));
    assert!(app.tabs[i].active_cmd.is_some());
}

/// The same for the filled areas of a block reference, which have no wire at
/// the click. Of two fills on top of each other the upper one goes first.
#[test]
fn layoff_instant_turns_off_the_layer_that_shows_the_clicked_block_fill() {
    use crate::command::StepInput;
    use document::{
        entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, PolylineEdge},
        types::{Vector2, Vector3},
        EntityType,
    };

    let layers = ["HOLDER", "LOWER", "UPPER"];
    let mut app = drawing_app("LINE");
    let _ = app.feed_command(StepInput::Escape);
    for name in layers {
        let _ = app.run_command_line(&format!("-LAYER NEW {name}"));
    }
    let i = app.active_tab;
    let fill = |layer: &str, x: f64| {
        let mut path = BoundaryPath::new();
        path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
            [(x, 0.0), (x + 20.0, 0.0), (x + 20.0, 20.0), (x, 20.0)]
                .map(|(x, y)| Vector2::new(x, y))
                .to_vec(),
            true,
        )));
        let mut hatch = Hatch::new();
        hatch.is_solid = true;
        hatch.paths.push(path);
        hatch.common.layer = layer.to_string();
        EntityType::Hatch(Box::new(hatch))
    };
    let scene = &mut app.tabs[i].scene;
    scene.define_block_raw(
        "Filled",
        Vector3::ZERO,
        vec![fill("0", 0.0), fill("LOWER", 40.0), fill("UPPER", 40.0)],
    );
    let mut insert = Insert::new("Filled", Vector3::ZERO);
    insert.common.layer = "HOLDER".into();
    scene.add_entity(EntityType::Insert(Box::new(insert)));
    scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(-5.0, -5.0, 0.0),
        glam::DVec3::new(65.0, 25.0, 0.0),
        800.0 / 600.0,
    );

    let _ = app.run_command_line("LAYOFF MODE INSTANT");
    for (x, want) in [
        (10.0, vec!["HOLDER"]),
        (50.0, vec!["HOLDER", "UPPER"]),
        (50.0, vec!["HOLDER", "LOWER", "UPPER"]),
    ] {
        let scene = &app.tabs[i].scene;
        let tile = scene.active_model_tile_bounds(800.0, 600.0);
        let camera = scene.view_state.camera.borrow().clone();
        let point = camera
            .project(
                glam::DVec3::new(x, 10.0, 0.0),
                iced::Rectangle::with_size(iced::Size::new(tile.width, tile.height)),
            )
            .unwrap();
        let at = Point::new(tile.x + point.x, tile.y + point.y);
        move_to(&mut app, at);
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        let table = &app.tabs[i].scene.session.document.layers;
        let off: Vec<_> = layers
            .into_iter()
            .filter(|name| table.get(name).unwrap().flags.off)
            .collect();
        assert_eq!(off, want, "the click at x {x}");
    }
}

#[test]
fn stretch_cursor_move_keeps_live_lines_visible_even_during_fast_pointer_updates() {
    use crate::command::{CadCommand, CmdResult};
    use crate::modules::draw::modify::stretch::StretchCommand;
    use document::{entities::Line, types::Vector3, EntityType};

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app.snapper.snap_enabled = false;
    app.snapper.grid_snap_on = false;
    app.snapper.otrack_enabled = false;
    app.drafting_settings.ortho_mode = false;
    app.prefs.polar = false;

    let handle = app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(40.0, 30.0, 0.0),
            Vector3::new(80.0, 30.0, 0.0),
        )));
    let wires = app.tabs[i].scene.wire_models_for(&[handle]);
    let window = (
        glam::DVec3::new(39.0, 29.0, -1.0),
        glam::DVec3::new(81.0, 31.0, 1.0),
    );
    let base = glam::DVec3::new(40.0, 30.0, 0.0);
    let mut cmd = StretchCommand::preselected(vec![handle], wires, window);
    assert!(matches!(cmd.on_point(base), CmdResult::NeedPoint));
    app.tabs[i].active_cmd = Some(Box::new(cmd));

    let preview_has_endpoint = |app: &OpenCADStudio, x: f32, y: f32| {
        app.tabs[i].scene.previews.preview_wires.iter().any(|wire| {
            wire.points
                .iter()
                .any(|pt| (pt[0] - x).abs() < 0.1 && (pt[1] - y).abs() < 0.1)
        })
    };
    let first = glam::DVec3::new(45.0, 40.0, 0.0);
    let _ = app.on_viewport_move(screen(&app, first));
    assert!(
        preview_has_endpoint(&app, 85.0, 40.0),
        "first cursor move must show the translated STRETCH line, not just its guide"
    );

    // A subsequent move normally takes the low-cost SnapDwell path.
    // Make the 60 Hz overlay budget due without sleeping.
    let dwell = app.snap_ui.snap_dwell.as_mut().expect("STRETCH dwell");
    dwell.last_preview_snap_at = Instant::now() - std::time::Duration::from_millis(250);
    let second = glam::DVec3::new(48.0, 42.0, 0.0);
    let _ = app.on_viewport_move(screen(&app, second));
    assert!(
        preview_has_endpoint(&app, 88.0, 42.0),
        "fast cursor move must update the STRETCH geometry, not hide it"
    );
}

/// Shift held through several PLINE points: each segment takes the axis
/// it is drawn along, without releasing Shift in between (#1422).
#[test]
fn shift_axis_lock_follows_each_new_segment() {
    let mut app = drawing_app("PLINE");
    let start = screen(&app, glam::DVec3::ZERO);
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(start)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    app.keys.shift_down = true;
    app.snap_ui.snap_dwell = None;
    let at = screen(&app, glam::DVec3::new(40.0, 3.0, 0.0));
    move_to(&mut app, at);
    let first = app.keys.axis_lock_dir.expect("locked to the first axis");
    assert!(first.x.abs() > 0.99, "{first:?}");
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    // Shift is still down: the next segment goes up.
    // The first move after the click drifts on along the old axis.
    for to in [
        glam::DVec3::new(40.4, 0.05, 0.0),
        glam::DVec3::new(43.0, 40.0, 0.0),
    ] {
        app.snap_ui.snap_dwell = None;
        let at = screen(&app, to);
        move_to(&mut app, at);
    }
    let second = app.keys.axis_lock_dir.expect("locked to the second axis");
    assert!(second.y.abs() > 0.99, "{second:?}");
}

#[test]
fn rapid_drafting_polar_matches_authoritative_point() {
    for (target, engaged) in [
        (glam::DVec3::new(40.0, 0.25, 0.0), true),
        (glam::DVec3::new(40.0, 20.0, 0.0), false),
    ] {
        let exercise = |force_full: bool| {
            let mut app = drawing_app("LINE");
            let i = app.active_tab;
            let start = screen(&app, glam::DVec3::ZERO);
            let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(start)));
            app.prefs.polar = true;
            app.prefs.polar_increment_deg = 90.0;
            let first = screen(&app, glam::DVec3::new(20.0, 0.0, 0.0));
            move_to(&mut app, first);
            assert!(app.snap_ui.snap_dwell.is_some());
            if force_full {
                app.snap_ui.snap_dwell = None;
            }
            let at = screen(&app, target);
            move_to(&mut app, at);
            assert_eq!(app.point_input.last_point, Some(glam::DVec3::ZERO));
            assert!(app.tabs[i].active_cmd.is_some());
            if !force_full {
                assert!(!app.snap_ui.snap_dwell.as_ref().unwrap().snap_resolved);
            }
            app.tabs[i].last_cursor_world
        };
        let full = exercise(true);
        let rapid = exercise(false);
        assert!(
            rapid.distance(full) < 0.001,
            "engaged={engaged}: {rapid:?} != {full:?}"
        );
        if engaged {
            assert!(rapid.y.abs() < 0.001);
        } else {
            assert!(rapid.distance(target) < 0.001);
        }
    }
}

/// Zoomed out, a grid row is a few pixels, so the grid point one row below
/// a polar ray is close enough for the ray to take it. It lands on the ray
/// straight above, where the grid column crosses it: polar keeps the grid
/// point's distance along the ray, not its distance from the last point,
/// which would end a 4000-long horizontal line at 4000.31 (#4938).
#[test]
fn polar_puts_a_grid_point_straight_onto_its_ray() {
    for force_full in [true, false] {
        let mut app = drawing_app("LINE");
        let i = app.active_tab;
        let per_unit = screen(&app, glam::DVec3::X).x - screen(&app, glam::DVec3::ZERO).x;
        // Four pixels between grid rows.
        let spacing = 4.0 / per_unit;
        let step = f64::from(spacing);
        app.snapper.grid_snap_on = true;
        app.snapper.snap_spacing_x = spacing;
        app.snapper.snap_spacing_y = spacing;
        app.prefs.polar = true;
        app.prefs.polar_increment_deg = 45.0;
        let start = screen(&app, glam::DVec3::ZERO);
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(start)));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        assert_eq!(app.point_input.last_point, Some(glam::DVec3::ZERO));
        let first = screen(&app, glam::DVec3::new(60.0 * step, -0.9 * step, 0.0));
        move_to(&mut app, first);
        if force_full {
            app.snap_ui.snap_dwell = None;
        }
        let at = screen(&app, glam::DVec3::new(80.0 * step, -0.9 * step, 0.0));
        move_to(&mut app, at);
        let point = app.tabs[i].last_cursor_world;
        assert!(
            (point.x - 80.0 * step).abs() < 1e-6 * step && point.y.abs() < 1e-6 * step,
            "full={force_full}: the point is at {point:?}, not on the ray above the grid \
             point ({}, 0)",
            80.0 * step
        );
    }
}

#[test]
fn rapid_drafting_3d_matches_authoritative_z_axis() {
    for polar in [false, true] {
        let exercise = |force_full: bool| {
            let mut app = drawing_app("LINE");
            let i = app.active_tab;
            let _ = app.apply_view_preset("SWISO");
            let start = screen(&app, glam::DVec3::ZERO);
            let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(start)));
            let anchor = app.point_input.last_point.expect("initial LINE point");
            app.drafting_settings.ortho_mode = !polar;
            app.prefs.polar = polar;
            app.prefs.polar_increment_deg = 90.0;
            let first = screen(&app, glam::DVec3::new(0.0, 0.0, 10.0));
            move_to(&mut app, first);
            assert!(app.snap_ui.snap_dwell.is_some());
            if force_full {
                app.snap_ui.snap_dwell = None;
            }
            let at = screen(&app, glam::DVec3::new(0.0, 0.0, 20.0));
            move_to(&mut app, at);
            assert_eq!(app.point_input.last_point, Some(anchor));
            (app.tabs[i].last_cursor_world, app.otrack.otrack_kind)
        };
        let full = exercise(true);
        let rapid = exercise(false);
        assert!(
            rapid.0.distance(full.0) < 0.001,
            "polar={polar}: {rapid:?} != {full:?}"
        );
        assert_eq!(rapid.1, full.1);
        assert!(rapid.0.distance(glam::DVec3::new(0.0, 0.0, 20.0)) < 0.001);
        assert_eq!(rapid.1, Some(crate::snap::TrackingKind::PlusZ));
    }
}

#[test]
fn throttle_axis_lock_matches_authoritative_move() {
    for explicit_angle in [false, true] {
        let exercise = |force_full: bool| {
            let mut app = drawing_app("LINE");
            // Shift is the axis lock with ortho off; with it on, Shift frees.
            app.drafting_settings.ortho_mode = explicit_angle;
            let i = app.active_tab;
            let start = screen(&app, glam::DVec3::ZERO);
            let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(start)));
            app.keys.shift_down = !explicit_angle;
            if explicit_angle {
                app.keys.angle_override = Some(glam::DVec3::X);
            }
            app.snap_ui.snap_dwell = None;
            let at = screen(&app, glam::DVec3::new(40.0, 10.0, 0.0));
            move_to(&mut app, at);
            assert!(app.keys.axis_lock_dir.is_some());
            if force_full {
                app.snap_ui.snap_dwell = None;
            }
            let at = screen(&app, glam::DVec3::new(10.0, 40.0, 0.0));
            move_to(&mut app, at);
            (app.tabs[i].last_cursor_world, app.keys.axis_lock_dir)
        };
        let full = exercise(true);
        let moving = exercise(false);
        assert!(
            moving.0.distance(full.0) < 0.001,
            "explicit angle={explicit_angle}: {moving:?} != {full:?}"
        );
        assert_eq!(moving.1, full.1);
    }
}

#[test]
fn throttle_axis_command_matches_authoritative_move() {
    struct AxisCommand;
    impl crate::command::CadCommand for AxisCommand {
        fn name(&self) -> &'static str {
            "AXIS_TEST"
        }
        fn prompt(&self) -> String {
            "Point on axis:".into()
        }
        fn on_enter(&mut self) -> crate::command::CmdResult {
            crate::command::CmdResult::NeedPoint
        }
        fn on_point(&mut self, _: glam::DVec3) -> crate::command::CmdResult {
            crate::command::CmdResult::NeedPoint
        }

        fn cursor_constraint(&self) -> Option<&dyn crate::command::CursorConstraint> {
            Some(self)
        }
    }

    impl crate::command::CursorConstraint for AxisCommand {
        fn cursor_axis(&self) -> Option<(glam::DVec3, glam::DVec3)> {
            Some((glam::DVec3::ZERO, glam::DVec3::X))
        }
    }
    let exercise = |force_full: bool| {
        let mut app = drawing_app("LINE");
        app.drafting_settings.ortho_mode = true;
        let i = app.active_tab;
        app.tabs[i].active_cmd = Some(Box::new(AxisCommand));
        let at = screen(&app, glam::DVec3::new(40.0, 10.0, 0.0));
        move_to(&mut app, at);
        if force_full {
            app.snap_ui.snap_dwell = None;
        }
        let at = screen(&app, glam::DVec3::new(10.0, 40.0, 0.0));
        move_to(&mut app, at);
        app.tabs[i].last_cursor_world
    };
    assert!(exercise(false).distance(exercise(true)) < 0.001);
}

#[test]
fn dimension_and_constrained_moves_coalesce_and_flush_preview() {
    let mut app = drawing_app("DIMLINEAR");
    app.drafting_settings.ortho_mode = true;
    let i = app.active_tab;
    let first = screen(&app, glam::DVec3::new(0.0, 0.0, 0.0));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(first)));
    let second = screen(&app, glam::DVec3::new(40.0, 0.0, 0.0));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(second)));
    let start = screen(&app, glam::DVec3::new(40.0, 15.0, 0.0));
    move_to(&mut app, start);
    app.snap_ui.snap_dwell.as_mut().unwrap().last_move_at = Instant::now();
    let _ = app.on_snap_dwell_tick();
    assert!(!app.tabs[i].scene.previews.preview_wires.is_empty());
    let bits = |wires: &[crate::scene::WireModel]| -> Vec<[u32; 3]> {
        wires[0]
            .points
            .iter()
            .map(|p| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()])
            .collect()
    };
    let initial = bits(&app.tabs[i].scene.previews.preview_wires);
    for y in 20..35 {
        let at = screen(&app, glam::DVec3::new(40.0, f64::from(y), 0.0));
        move_to(&mut app, at);
    }
    assert!(
        app.snap_ui.snap_dwell.as_ref().unwrap().preview_dirty,
        "rapid constrained dimension moves must defer full snap/preview rebuild"
    );
    assert!(!app.snap_ui.snap_dwell.as_ref().unwrap().snap_resolved);
    assert_eq!(bits(&app.tabs[i].scene.previews.preview_wires), initial);
    app.snap_ui.snap_dwell.as_mut().unwrap().last_move_at = Instant::now();
    let _ = app.on_snap_dwell_tick();
    assert!(!app.snap_ui.snap_dwell.as_ref().unwrap().preview_dirty);
    assert_ne!(bits(&app.tabs[i].scene.previews.preview_wires), initial);
}

#[test]
fn otrack_departure_resets_acquired_latch_after_removing_final_reference() {
    use crate::snap::SnapType;
    use document::{entities::Line, types::Vector3, EntityType};
    let mut app = drawing_app("LINE");
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(40.0, 30.0, 0.0),
            Vector3::new(80.0, 30.0, 0.0),
        )));
    app.snapper.snap_enabled = true;
    app.snapper.enabled.clear();
    app.snapper.enabled.insert(SnapType::Endpoint);
    app.snapper.otrack_enabled = true;
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let _ = app.run_command_line("ZOOM EXTENTS");
    let _ = app.run_command_line("LINE");

    let at = screen(&app, glam::DVec3::new(40.0, 30.0, 0.0));
    let away = screen(&app, glam::DVec3::new(40.0, 100.0, 0.0));
    let at_jitter = Point::new(at.x + 1.0, at.y + 1.0);

    // 1. Move to A and stationary dwell to acquire A.
    move_to(&mut app, at);
    for _ in 0..6 {
        app.snap_ui.snap_dwell.as_mut().unwrap().last_move_at =
            Instant::now() - std::time::Duration::from_millis(100);
        if app.snapper.dwell_since.is_some() {
            app.snapper.dwell_since = Some(Instant::now() - std::time::Duration::from_millis(300));
        }
        let _ = app.update(Message::Snap(SnapMsg::DwellTick));
    }
    assert_eq!(
        app.snapper.tracking_points.len(),
        1,
        "point A must be acquired initially"
    );

    // Small jitter within aperture must not toggle or reset.
    move_to(&mut app, at_jitter);
    let _ = app.update(Message::Snap(SnapMsg::DwellTick));
    assert_eq!(
        app.snapper.tracking_points.len(),
        1,
        "jitter within aperture must not toggle"
    );

    // 2. Leave and return.
    move_to(&mut app, away);
    move_to(&mut app, at);

    // 3. Stationary dwell removes final point A.
    for _ in 0..6 {
        app.snap_ui.snap_dwell.as_mut().unwrap().last_move_at =
            Instant::now() - std::time::Duration::from_millis(100);
        if app.snapper.dwell_since.is_some() {
            app.snapper.dwell_since = Some(Instant::now() - std::time::Duration::from_millis(300));
        }
        let _ = app.update(Message::Snap(SnapMsg::DwellTick));
    }
    assert_eq!(
        app.snapper.tracking_points.len(),
        0,
        "dwelling on A again removes final reference"
    );

    // 4. Rapid departure and return.
    move_to(&mut app, away);
    move_to(&mut app, at);

    // 5. Stationary dwell must reacquire A.
    for _ in 0..6 {
        if let Some(dwell) = app.snap_ui.snap_dwell.as_mut() {
            dwell.last_move_at = Instant::now() - std::time::Duration::from_millis(100);
        }
        if app.snapper.dwell_since.is_some() {
            app.snapper.dwell_since = Some(Instant::now() - std::time::Duration::from_millis(300));
        }
        let _ = app.update(Message::Snap(SnapMsg::DwellTick));
    }
    assert_eq!(
        app.snapper.tracking_points.len(),
        1,
        "point A must reacquire after departure and stationary dwell"
    );
}

#[test]
fn parallel_snap_acquires_reference_on_line_interior() {
    use crate::snap::SnapType;
    use document::{entities::Line, types::Vector3, EntityType};
    let mut app = drawing_app("LINE");
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(40.0, 30.0, 0.0),
            Vector3::new(80.0, 30.0, 0.0),
        )));
    app.snapper.snap_enabled = true;
    app.snapper.enabled.clear();
    app.snapper.enabled.insert(SnapType::Parallel);
    app.snapper.otrack_enabled = true;
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let _ = app.run_command_line("ZOOM EXTENTS");
    let _ = app.run_command_line("LINE");

    let interior = screen(&app, glam::DVec3::new(60.0, 30.0, 0.0));
    assert!((0.0..800.0).contains(&interior.x) && (0.0..600.0).contains(&interior.y));

    move_to(&mut app, interior);
    std::thread::sleep(std::time::Duration::from_millis(160));
    move_to(&mut app, interior);

    assert!(
        app.snapper.parallel_ref.is_some(),
        "Parallel snap must acquire reference on line interior when Parallel is enabled"
    );
    let (dir, pt) = app.snapper.parallel_ref.unwrap();
    assert!((dir.x.abs() - 1.0).abs() < 0.001);
    assert!((pt.y - 30.0).abs() < 0.001);
}

/// While a draw command waits for its next point, wheel-zooming moves the
/// dynamic-input guide anchor with the view instead of leaving it at its
/// old pixel until the next cursor move.
#[test]
fn dynamic_input_guide_anchor_follows_a_wheel_zoom() {
    use crate::command::StepInput;
    let mut app = drawing_app("CIRCLE");
    let i = app.active_tab;
    let centre = glam::DVec3::new(10.0, 10.0, 0.0);
    let _ = app.feed_command(StepInput::Point(centre));
    let at = screen(&app, glam::DVec3::new(30.0, 25.0, 0.0));
    move_to(&mut app, at);
    let before = app.tabs[i].last_point_screen.expect("guide anchor");

    app.prefs.touchpad_pan = false;
    app.keys.ctrl_down = false;
    app.prefs.zoom_wheel_reversed = false;
    let _ = app.update(Message::Viewport(ViewportMsg::Scroll(iced::mouse::ScrollDelta::Lines {
        x: 0.0,
        y: 3.0,
    })));

    let after = app.tabs[i].last_point_screen.expect("guide anchor");
    let expected = screen(&app, centre);
    assert!(
        (after.x - expected.x).abs() < 0.01 && (after.y - expected.y).abs() < 0.01,
        "anchor {after:?} must sit on the projected centre {expected:?}"
    );
    assert!(
        (after.x - before.x).abs() > 1.0 || (after.y - before.y).abs() > 1.0,
        "the zoom must have moved the anchor"
    );
}

/// A click on a grip starts the guide at that line's other end and the length
/// change at 0 before the mouse moves: neither the last command's guide nor
/// the one of the grip clicked before stays on screen.
#[test]
fn a_clicked_grip_starts_its_own_guide_before_the_mouse_moves() {
    use document::EntityType;
    let mut app = drawing_app("LINE");
    app.prefs.dyn_input = true;
    let i = app.active_tab;
    let ends = [
        (glam::DVec3::new(-40.0, -30.0, 0.0), glam::DVec3::new(-20.0, 25.0, 0.0)),
        (glam::DVec3::new(10.0, -28.0, 0.0), glam::DVec3::new(30.0, 22.0, 0.0)),
    ];
    for (n, (start, end)) in ends.into_iter().enumerate() {
        if n > 0 {
            let _ = app.run_command_line("LINE");
        }
        for point in [start, end] {
            let at = screen(&app, point);
            move_to(&mut app, at);
            click(&mut app, point);
        }
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert!(app.tabs[i].active_cmd.is_none());
    }
    let lines: Vec<_> = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .filter(|entity| matches!(entity, EntityType::Line(_)))
        .map(|entity| entity.common().handle)
        .collect();
    assert_eq!(lines.len(), 2);
    for (handle, (start, end)) in lines.into_iter().zip(ends) {
        app.tabs[i].scene.select_entity(handle, true);
        app.refresh_selected_grips();
        // Two pixels beside the grip, as a hand does.
        let grip = screen(&app, end);
        let press = Point::new(grip.x + 2.0, grip.y + 1.0);
        move_to(&mut app, press);
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(press)));
        let hot = app.tabs[i].active_grip.as_ref().expect("a hot grip");
        assert_eq!(hot.handle, handle);
        let guide = app.tabs[i].last_point_screen.expect("a guide");
        let other_end = screen(&app, start);
        assert!(
            (guide.x - other_end.x).abs() < 0.01 && (guide.y - other_end.y).abs() < 0.01,
            "the guide starts at {guide:?}, not at the line's other end {other_end:?}"
        );
        let cursor = app.tabs[i].last_cursor_world;
        // The ends were clicked on screen: exact to a pixel fraction only, while
        // the press is two whole pixels beside the grip.
        assert!(cursor.distance(end) < 1e-4, "the values start at {cursor:?}");
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert!(app.tabs[i].active_grip.is_none());
    }
}

fn rubber_band_drawn(app: &OpenCADStudio) -> bool {
    let (segment, wires) = app.tabs[app.active_tab].scene.shown_rubber_band();
    segment.is_some() || !wires.is_empty()
}

/// While the middle button drags the view, a command draws neither its
/// rubber band nor its guide; the release brings both back.
#[test]
fn a_middle_button_pan_hides_the_drawing_feedback_until_release() {
    use crate::command::StepInput;
    let mut app = drawing_app("CIRCLE");
    let i = app.active_tab;
    let _ = app.feed_command(StepInput::Point(glam::DVec3::new(10.0, 10.0, 0.0)));
    let from = screen(&app, glam::DVec3::new(30.0, 25.0, 0.0));
    move_to(&mut app, from);
    assert!(app.tabs[i].scene.drawing_feedback_shown());
    assert!(rubber_band_drawn(&app), "the circle follows the cursor");

    let _ = app.update(Message::Viewport(ViewportMsg::MiddlePress));
    move_to(&mut app, Point::new(from.x + 120.0, from.y - 60.0));
    assert!(
        !app.tabs[i].scene.drawing_feedback_shown(),
        "a view being dragged shows no guide"
    );
    assert!(
        !rubber_band_drawn(&app),
        "a view being dragged shows no rubber band"
    );

    let _ = app.update(Message::Viewport(ViewportMsg::MiddleRelease));
    assert!(app.tabs[i].scene.drawing_feedback_shown());
    assert!(rubber_band_drawn(&app));
}

/// The release of a pan puts the guide and the rubber band back under
/// the cursor, without waiting for the mouse to move again.
#[test]
fn a_pan_release_puts_the_drawing_feedback_back_under_the_cursor() {
    use crate::command::StepInput;
    let mut app = drawing_app("CIRCLE");
    let i = app.active_tab;
    let centre = glam::DVec3::new(10.0, 10.0, 0.0);
    let _ = app.feed_command(StepInput::Point(centre));
    let from = screen(&app, glam::DVec3::new(30.0, 25.0, 0.0));
    move_to(&mut app, from);
    assert_eq!(app.tabs[i].last_cursor_screen, from);
    let before = app.tabs[i].last_point_screen.expect("guide anchor");

    let _ = app.update(Message::Viewport(ViewportMsg::MiddlePress));
    let to = Point::new(from.x + 120.0, from.y - 60.0);
    move_to(&mut app, to);
    let _ = app.update(Message::Viewport(ViewportMsg::MiddleRelease));
    let near = |a: Point, b: Point| (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01;
    let cursor = app.tabs[i].last_cursor_screen;
    assert!(
        near(cursor, to),
        "the guide ends at the cursor {to:?}, not at {cursor:?}"
    );
    let anchor = app.tabs[i].last_point_screen.expect("guide anchor");
    let expected = screen(&app, centre);
    assert!(
        near(anchor, expected),
        "anchor {anchor:?} must sit on the projected centre {expected:?}"
    );
    assert!(
        (anchor.x - before.x).abs() > 1.0 || (anchor.y - before.y).abs() > 1.0,
        "the pan must have moved the view"
    );
    let end = screen(&app, app.tabs[i].last_cursor_world);
    assert!(
        near(end, to),
        "the rubber band ends under the cursor {to:?}, not at {end:?}"
    );
}

#[test]
fn line_and_pline_keep_the_snapped_first_vertex_during_preview() {
    use crate::snap::SnapType;
    use document::{entities::Line, types::Vector3, EntityType};

    for command in ["LINE", "PLINE"] {
        let mut app = drawing_app(command);
        let i = app.active_tab;
        app.tabs[i].scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 30.0, 0.0),
            Vector3::new(100.0, 30.0, 0.0),
        )));
        app.snapper.snap_enabled = true;
        app.snapper.enabled = [SnapType::Endpoint, SnapType::Midpoint,
            SnapType::Perpendicular, SnapType::Nearest].into_iter().collect();
        app.snapper.osnap_radius_px = 8.0;

        let start = glam::DVec3::new(35.0, 30.0, 0.0);
        let at = screen(&app, start);
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
        let fixed = app.point_input.last_point.expect("first point must be fixed");
        assert!(fixed.distance(start) < 0.001, "{command}: {fixed:?}");

        for target in [glam::DVec3::new(55.0, 50.0, 0.0), glam::DVec3::new(75.0, 70.0, 0.0)] {
            let at = screen(&app, target);
            move_to(&mut app, at);
            let _ = app.on_snap_dwell_tick();
            assert_eq!(app.point_input.last_point, Some(fixed), "{command}");
            let preview = &app.tabs[i].scene.previews.preview_wires[0];
            let actual = glam::DVec3::from_array(preview.points[0].map(f64::from));
            assert!(actual.distance(fixed) < 0.001, "{command}: {actual:?}");
        }
    }
}

#[test]
fn nearest_holds_on_the_live_pass_while_moving_along_a_line() {
    use document::{entities::Line, types::Vector3, EntityType};
    let mut app = drawing_app("LINE");
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(5.0, 10.0, 0.0),
        Vector3::new(40.0, 10.0, 0.0),
    )));
    app.snapper.snap_enabled = true;
    app.snapper.enabled = [crate::snap::SnapType::Endpoint, crate::snap::SnapType::Nearest]
        .into_iter()
        .collect();
    // The first move has no dwell yet and takes the full pass; the rest are live passes.
    app.snap_ui.snap_dwell = None;
    for x in [12.0, 14.0, 16.0, 18.0, 20.0] {
        if let Some(dwell) = app.snap_ui.snap_dwell.as_mut() {
            dwell.last_preview_snap_at = Instant::now() - std::time::Duration::from_millis(250);
        }
        let mut at = screen(&app, glam::DVec3::new(x, 10.0, 0.0));
        at.y += 3.0;
        move_to(&mut app, at);
        let hit = app.tabs[i].snap_result.expect("a Nearest snap on every move");
        assert_eq!(hit.snap_type, crate::snap::SnapType::Nearest, "x {x}");
        let world = app.tabs[i].last_cursor_world;
        assert!((world.y - 10.0).abs() < 1e-6, "x {x}: the point left the line ({world:?})");
    }
}

/// Finding 152: a drawing command's rubber band is drawn at the current
/// lineweight (here 0.50 mm), as the object is once added, not hairline.
#[test]
fn drawing_preview_takes_the_current_lineweight() {
    use document::types::LineWeight;
    let mut app = drawing_app("LINE");
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.current_line_weight = 50;
    let want = crate::scene::view::render::lineweight_to_px(&LineWeight::from_value(50));
    assert!(want > 1.5, "0.50 mm is wider than a hairline: {want}");
    let at = screen(&app, glam::DVec3::new(40.0, 30.0, 0.0));
    let _ = app.update(Message::Viewport(crate::ui::messages::ViewportMsg::LeftPressAt(at)));
    for x in [70.0, 80.0] {
        let at = screen(&app, glam::DVec3::new(x, 50.0, 0.0));
        move_to(&mut app, at);
        let _ = app.on_snap_dwell_tick();
    }
    let weights: Vec<f32> = app.tabs[i]
        .scene
        .previews
        .preview_wires
        .iter()
        .map(|wire| wire.line_weight_px)
        .collect();
    assert!(
        weights.iter().any(|w| (w - want).abs() < 1e-3),
        "preview weights {weights:?}, want {want}"
    );
}

/// #3519: with ORTHO on, a distance typed after a typed point, without a
/// mouse move in between, runs along the drafted axis too, not along the
/// raw cursor direction.
#[test]
fn ortho_holds_for_a_second_typed_distance_without_a_mouse_move() {
    let mut app = drawing_app("LINE");
    let i = app.active_tab;
    app.drafting_settings.ortho_mode = true;
    app.prefs.dyn_input = true;
    let at = screen(&app, glam::DVec3::ZERO);
    move_to(&mut app, at);
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    let start = app.point_input.last_point.unwrap();
    let off_axis = screen(&app, glam::DVec3::new(30.0, 100.0, 0.0));
    move_to(&mut app, off_axis);
    for step in 1..=2 {
        assert!(!app.tabs[i].dyn_fields.is_empty(), "step {step}: no boxes");
        app.tabs[i].dyn_fields[0].buffer = Some("10".into());
        let _ = app.try_dyn_commit();
        let point = app.point_input.last_point.unwrap();
        assert!((point.x - start.x).abs() < 1e-9, "step {step}: {point:?}");
        assert!((point.y - start.y - 10.0 * f64::from(step)).abs() < 1e-9, "step {step}: {point:?}");
    }
}

/// #5086: `@100<45` then one Enter places the point: `<` after a typed
/// distance moves on to the angle box instead of becoming an angle override
/// that waits for another Enter.
#[test]
fn polar_entry_typed_with_dynamic_input_takes_one_enter() {
    let mut app = drawing_app("LINE");
    app.prefs.dyn_input = true;
    let at = screen(&app, glam::DVec3::ZERO);
    move_to(&mut app, at);
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    let start = app.point_input.last_point.unwrap();
    let off = screen(&app, glam::DVec3::new(30.0, 10.0, 0.0));
    move_to(&mut app, off);
    for c in "@100<45".chars() {
        let _ = app.update(Message::CommandLine(
            crate::ui::command_line::CommandLineMsg::AppendChar(c.to_string()),
        ));
    }
    let _ = app.update(Message::CommandLine(
        crate::ui::command_line::CommandLineMsg::Submit,
    ));
    let point = app.point_input.last_point.unwrap();
    let want = start + glam::DVec3::new(1.0, 1.0, 0.0).normalize() * 100.0;
    assert!(point.distance(want) < 1e-6, "{point:?}, want {want:?}");
}

/// Types as a US keyboard does: `@`, `<` and capitals come with Shift.
fn type_with_shift(app: &mut OpenCADStudio, text: &str) {
    for c in text.chars() {
        let shift = c.is_ascii_uppercase() || "@<".contains(c);
        let _ = app.update(Message::SetModifiers { shift, ctrl: false, alt: false });
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(c.to_string())));
        let _ = app.update(Message::SetModifiers { shift: false, ctrl: false, alt: false });
    }
}

/// `command` on a selected line from the origin to (4, 0).
fn edit_a_line(command: &str) -> OpenCADStudio {
    let mut app = drawing_app("LINE");
    let i = app.active_tab;
    let _ = app.run_command_line("CANCEL");
    app.tabs[i].active_cmd = None;
    let line = document::entities::Line::from_points(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(4.0, 0.0, 0.0),
    );
    let handle = app.tabs[i].scene.add_entity(document::EntityType::Line(line));
    app.tabs[i].scene.select_entity(handle, true);
    let _ = app.run_command_line(command);
    app
}

fn click(app: &mut OpenCADStudio, at: glam::DVec3) {
    let at = screen(app, at);
    move_to(app, at);
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
}

/// The `<` of a typed polar point is Shift+`,` on a US keyboard, which is also
/// the temporary Center override. After a typed distance it is the angle sign:
/// taken as the override, `@1.5<-12` became `1.5-12` and MOVE went 10.5 to the
/// left without a word. LINE and COPY have keywords at that step, where the
/// override does not reach.
#[test]
fn a_polar_point_typed_with_shift_keeps_its_angle_sign() {
    for (typed, angle) in [("@1.5<-12", -12.0_f64), ("@1.5<12", 12.0)] {
        let step = glam::DVec3::new(angle.to_radians().cos(), angle.to_radians().sin(), 0.0) * 1.5;
        for command in ["LINE", "MOVE", "COPY"] {
            let mut app = if command == "LINE" { drawing_app("LINE") } else { edit_a_line(command) };
            app.prefs.dyn_input = true;
            let i = app.active_tab;
            click(&mut app, glam::DVec3::ZERO);
            let start = app.point_input.last_point.unwrap();
            let aside = screen(&app, glam::DVec3::new(30.0, 10.0, 0.0));
            move_to(&mut app, aside);
            type_with_shift(&mut app, typed);
            let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            let want = start + step;
            let ends: Vec<glam::DVec3> = app.tabs[i]
                .scene
                .session
                .document
                .entities()
                .filter_map(|entity| match entity {
                    document::EntityType::Line(l) if command == "LINE" => {
                        Some(glam::DVec3::new(l.end.x, l.end.y, l.end.z))
                    }
                    document::EntityType::Line(l) => {
                        Some(glam::DVec3::new(l.start.x, l.start.y, l.start.z) + start)
                    }
                    _ => None,
                })
                .collect();
            assert!(
                ends.iter().any(|end| end.distance(want) < 1e-6),
                "{command} {typed}: {ends:?}, want {want:?}"
            );
        }
    }
}

/// With nothing typed in the field the same key still is the Center override,
/// also in the box after a finished one; a capital after a digit is a keyword.
#[test]
fn shift_overrides_wait_for_an_empty_field() {
    let mut app = edit_a_line("MOVE");
    app.prefs.dyn_input = true;
    click(&mut app, glam::DVec3::ZERO);
    let aside = screen(&app, glam::DVec3::new(30.0, 10.0, 0.0));
    move_to(&mut app, aside);
    app.keys.shift_down = true;
    for (typed, takes_center) in [("", true), ("5", false), ("5,", true)] {
        for field in &mut app.tabs[app.active_tab].dyn_fields {
            field.buffer = None;
        }
        app.tabs[app.active_tab].dyn_active = 0;
        for c in typed.chars() {
            let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(c.to_string())));
        }
        let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("<".into())));
        assert_eq!(
            app.snapper.pending_override() == Some(Some(crate::snap::SnapType::Center)),
            takes_center,
            "{typed:?}"
        );
        app.release_held_override();
    }
    let mut app = drawing_app("CIRCLE");
    app.prefs.dyn_input = true;
    move_to(&mut app, aside);
    type_with_shift(&mut app, "2P");
    assert_eq!(app.command_line.input, "2P");
}

/// A typed rotation angle turns the same way wherever the cursor is, also when
/// the pointer moves after typing, and the box shows the angle that typing it
/// would give.
#[test]
fn a_typed_rotation_angle_does_not_depend_on_the_cursor() {
    for command in ["ROTATE", "3DROTATE"] {
        for (typed, degrees) in [("23.5", 23.5_f64), ("200", 200.0), ("270", 270.0), ("-30", -30.0)] {
            for side in [20.0, -20.0] {
                for moves_after_typing in [false, true] {
                    let mut app = edit_a_line(command);
                    app.prefs.dyn_input = true;
                    let i = app.active_tab;
                    let base = glam::DVec3::ZERO;
                    click(&mut app, base);
                    if command == "3DROTATE" {
                        type_with_shift(&mut app, "Z");
                        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
                    }
                    let aside = screen(&app, glam::DVec3::new(30.0, side, 0.0));
                    move_to(&mut app, aside);
                    type_with_shift(&mut app, typed);
                    if moves_after_typing {
                        let aside = screen(&app, glam::DVec3::new(25.0, side, 0.0));
                        move_to(&mut app, aside);
                    }
                    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
                    let turned = app.tabs[i]
                        .scene
                        .session
                        .document
                        .entities()
                        .find_map(|entity| match entity {
                            document::EntityType::Line(l) => {
                                Some((l.end.y - l.start.y).atan2(l.end.x - l.start.x))
                            }
                            _ => None,
                        })
                        .unwrap();
                    let off = (turned - degrees.to_radians()).sin().abs()
                        + (1.0 - (turned - degrees.to_radians()).cos());
                    assert!(
                        off < 1e-6,
                        "{command} {typed}, cursor at y {side}, moved {moves_after_typing}: turned {}",
                        turned.to_degrees()
                    );
                }
            }
        }
    }
}

/// Object snap tracking lines a point up with the middle of a line and with
/// the end of a line parallel to the one being drawn (#6258).
#[test]
fn tracking_aligns_with_a_midpoint_and_with_the_end_of_a_parallel_line() {
    use crate::snap::SnapType;
    use document::{entities::Line, types::Vector3, EntityType};
    for (snap, acquired, polar) in [
        (SnapType::Midpoint, glam::DVec3::new(10.0, 40.0, 0.0), true),
        (SnapType::Endpoint, glam::DVec3::new(10.0, 20.0, 0.0), true),
        (SnapType::Midpoint, glam::DVec3::new(10.0, 40.0, 0.0), false),
        (SnapType::Endpoint, glam::DVec3::new(10.0, 20.0, 0.0), false),
    ] {
        let mut app = drawing_app("LINE");
        let i = app.active_tab;
        app.tabs[i].scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(10.0, 20.0, 0.0),
            Vector3::new(10.0, 60.0, 0.0),
        )));
        app.snapper.snap_enabled = true;
        app.snapper.enabled = [snap].into_iter().collect();
        app.snapper.otrack_enabled = true;
        app.prefs.polar = polar;
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        let _ = app.run_command_line("ZOOM W -20,-20 100,70");
        let _ = app.run_command_line_streaming("LINE 70,0", false);
        assert!(app.tabs[i].active_cmd.is_some() && app.point_input.last_point.is_some());
        let at = screen(&app, acquired);
        move_to(&mut app, at);
        move_to(&mut app, at);
        for _ in 0..6 {
            if let Some(dwell) = app.snap_ui.snap_dwell.as_mut() {
                dwell.last_move_at = Instant::now() - std::time::Duration::from_millis(100);
            }
            if app.snapper.dwell_since.is_some() {
                app.snapper.dwell_since = Some(Instant::now() - std::time::Duration::from_millis(300));
            }
            let _ = app.update(Message::Snap(SnapMsg::DwellTick));
        }
        assert_eq!(app.snapper.tracking_points.len(), 1);
        // A little off the point above the start and level with the acquired one.
        let near = screen(&app, glam::DVec3::new(70.0, acquired.y, 0.0));
        app.snap_ui.snap_dwell = None;
        move_to(&mut app, Point::new(near.x + 2.0, near.y + 3.0));
        let found = app.tabs[i].last_cursor_world;
        assert!((found.y - acquired.y).abs() < 1e-9, "{snap:?} {found}");
        // With polar tracking the point also stays above the start.
        assert_eq!((found.x - 70.0).abs() < 1e-9, polar, "{snap:?} {found}");
    }
}
