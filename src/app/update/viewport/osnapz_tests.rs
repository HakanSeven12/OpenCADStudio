//! OSNAPZ 2: looking straight down, a line snapped to something high up stays
//! on the drawing plane; in a tilted view it takes the height.

use super::*;
use crate::app::OpenCADStudio;
use crate::snap::SnapType;
use crate::ui::messages::ViewportMsg;
use glam::DVec3;

const W: f32 = 1600.0;
const H: f32 = 900.0;
const HIGH: DVec3 = DVec3::new(10.0, 5.0, 20.19);

/// The level of a line's start, clicked on the end of a line at 20.19: as
/// the marker shows it, and as the click takes it.
fn line_from_the_high_end(osnapz: i16, view: &str) -> (Option<f64>, Option<f64>) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let line = document::entities::Line::from_coords(-30.0, 5.0, HIGH.z, HIGH.x, HIGH.y, HIGH.z);
    app.tabs[i].scene.add_entity(document::EntityType::Line(line));
    app.set_osnapz(osnapz);
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (W, H);
    let _ = app.run_command_line(view);
    let _ = app.run_command_line("ZOOM E");
    app.tabs[i].scene.sync_tiles_from_panes(W, H);
    app.snapper.snap_enabled = true;
    app.snapper.enabled = [SnapType::Endpoint].into_iter().collect();
    let _ = app.run_command_line("LINE");
    let at = {
        let camera = app.tabs[i].scene.view_state.camera.borrow();
        camera.project(HIGH, iced::Rectangle::with_size(iced::Size::new(W, H))).unwrap()
    };
    let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(at.x, at.y))));
    let marked = app.tabs[i].snap_result.map(|hit| hit.world.z);
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(Point::new(at.x, at.y))));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    (marked, app.point_input.last_point.map(|start| start.z))
}

#[test]
fn a_height_under_the_cursor_counts_only_in_a_tilted_view() {
    let cases = [
        (2, "-VIEW TOP", 0.0),
        (2, "-VIEW SWISO", HIGH.z),
        (0, "-VIEW TOP", HIGH.z),
        (1, "-VIEW SWISO", 0.0),
    ];
    for (osnapz, view, level) in cases {
        let (marked, clicked) = line_from_the_high_end(osnapz, view);
        for z in [marked, clicked] {
            assert!(
                z.is_some_and(|z| (z - level).abs() < 1e-6),
                "OSNAPZ {osnapz}, {view}: {marked:?}, {clicked:?}"
            );
        }
    }
}

/// OSOPTIONS 2 reaches the strokes of hatch patterns in every open drawing, 3
/// leaves them out, and any other bits are kept.
#[test]
fn osoptions_decides_whether_snaps_reach_hatch_patterns() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for (value, reached) in [("2", true), ("3", false), ("4", true), ("7", false), ("8", false)] {
        let _ = app.run_command_line(&format!("OSOPTIONS {value}"));
        assert_eq!(app.tabs[i].scene.display_settings.display_options.hatch_osnap, reached, "{value}");
    }
    assert_eq!(app.prefs.os_options, 7, "8 is refused");
}

/// The middle of a pattern stroke, 7 units long, is found with OSOPTIONS 2
/// alone, and at its new place after the hatch moved.
#[test]
fn snaps_reach_the_strokes_of_a_hatch_and_follow_it() {
    use document::entities::hatch::HatchPatternLine;
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
    use crate::command::EntityTransform;
    use document::types::Vector2;
    let mut hatch = Hatch::new();
    hatch.is_solid = false;
    hatch.pattern.name = "TEST".into();
    hatch.pattern.lines = vec![HatchPatternLine {
        angle: 0.0,
        base_point: Vector2::new(0.0, 1.0),
        offset: Vector2::new(0.0, 2.0),
        dash_lengths: Vec::new(),
    }];
    let corners = [(0.0, 0.0), (7.0, 0.0), (7.0, 10.0), (0.0, 10.0)];
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners.map(|(x, y)| Vector2::new(x, y)).to_vec(), true)));
    hatch.paths.push(path);

    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let handle = app.tabs[i].scene.add_entity(document::EntityType::Hatch(Box::new(hatch)));
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (W, H);
    let _ = app.run_command_line("ZOOM W -20,-20 40,30");
    app.tabs[i].scene.sync_tiles_from_panes(W, H);
    app.snapper.snap_enabled = true;
    app.snapper.enabled = [SnapType::Midpoint].into_iter().collect();
    let _ = app.run_command_line("LINE");
    let middle = |app: &mut OpenCADStudio, at: DVec3| {
        let screen = {
            let camera = app.tabs[i].scene.view_state.camera.borrow();
            camera.project(at, iced::Rectangle::with_size(iced::Size::new(W, H))).unwrap()
        };
        // A move right after another one waits for the cursor to rest.
        app.snap_ui.snap_dwell = None;
        // Nor does it wait for a frame after a pass that took long here.
        app.pointer_pulses.move_pass_due = None;
        app.tabs[i].snap_result = None;
        let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(screen.x, screen.y))));
        app.tabs[i].snap_result.is_some_and(|hit| hit.snap_type == SnapType::Midpoint && hit.world.distance(at) < 1e-6)
    };
    let first = DVec3::new(3.5, 5.0, 0.0);
    assert!(!middle(&mut app, first));
    let _ = app.run_command_line("OSOPTIONS 2");
    let _ = app.run_command_line("LINE");
    assert!(middle(&mut app, first));
    app.tabs[i].scene.transform_entities(&[handle], &EntityTransform::Translate(DVec3::new(15.0, 0.0, 0.0)));
    assert!(middle(&mut app, first + DVec3::X * 15.0));
    assert!(!middle(&mut app, first));
    let _ = app.run_command_line("OSOPTIONS 3");
    let _ = app.run_command_line("LINE");
    assert!(!middle(&mut app, first + DVec3::X * 15.0));
}
