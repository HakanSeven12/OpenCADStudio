//! The sheet of a paper layout offers its corners and the middles of its sides
//! to object snap.

use super::*;
use crate::app::OpenCADStudio;
use crate::snap::SnapType;
use crate::ui::messages::ViewportMsg;
use document::entities::Line;
use document::{EntityType, Handle};
use glam::DVec3;

const W: f32 = 1600.0;
const H: f32 = 900.0;

/// An empty layout, all of its sheet in view, with Endpoint and Midpoint on.
fn layout() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (W, H);
    app.tabs[i].scene.set_current_layout("Layout1".into());
    let ((x0, y0), (x1, y1)) = sheet(&app);
    let _ = app.run_command_line(&format!(
        "ZOOM W {},{} {},{}",
        x0 - 20.0,
        y0 - 20.0,
        x1 + 20.0,
        y1 + 20.0
    ));
    app.snapper.snap_enabled = true;
    app.snapper.enabled = [SnapType::Endpoint, SnapType::Midpoint]
        .into_iter()
        .collect();
    app
}

fn sheet(app: &OpenCADStudio) -> ((f64, f64), (f64, f64)) {
    app.tabs[app.active_tab]
        .scene
        .paper_limits()
        .expect("a paper layout")
}

fn screen(app: &OpenCADStudio, at: DVec3) -> Point {
    let camera = app.tabs[app.active_tab].scene.view_state.camera.borrow();
    let p = camera
        .project(at, iced::Rectangle::with_size(iced::Size::new(W, H)))
        .unwrap();
    Point::new(p.x, p.y)
}

/// Moves the cursor a few pixels beside `at` and returns the marker there.
fn hover(app: &mut OpenCADStudio, at: DVec3) -> Option<crate::snap::SnapResult> {
    let p = screen(app, at);
    app.snap_ui.snap_dwell = None;
    app.pointer_pulses.move_pass_due = None;
    let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(
        p.x + 3.0,
        p.y - 2.0,
    ))));
    app.tabs[app.active_tab].snap_result
}

/// The corners and the middles of the sides, with the snap each one answers to.
fn targets(app: &OpenCADStudio) -> Vec<(DVec3, SnapType)> {
    let ((x0, y0), (x1, y1)) = sheet(app);
    let (xm, ym) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|p| (p, SnapType::Endpoint));
    let middles = [(xm, y0), (x1, ym), (xm, y1), (x0, ym)].map(|p| (p, SnapType::Midpoint));
    corners
        .into_iter()
        .chain(middles)
        .map(|((x, y), kind)| (DVec3::new(x, y, 0.0), kind))
        .collect()
}

#[test]
fn the_corners_and_side_middles_of_the_sheet_snap() {
    let mut app = layout();
    let _ = app.run_command_line("LINE");
    for (at, kind) in targets(&app) {
        let hit = hover(&mut app, at).unwrap_or_else(|| panic!("no snap at {at}"));
        assert_eq!(hit.snap_type, kind, "{at}");
        assert!(
            hit.world.distance(at) < 1e-9,
            "{} instead of {at}",
            hit.world
        );
        let negative_zero = |v: f64| v == 0.0 && v.is_sign_negative();
        assert!(
            !negative_zero(hit.world.x) && !negative_zero(hit.world.y),
            "-0 at {at}"
        );
    }
}

#[test]
fn a_click_beside_the_corner_places_the_point_on_it() {
    let mut app = layout();
    let i = app.active_tab;
    let _ = app.run_command_line("LINE");
    let ((x0, y0), (x1, y1)) = sheet(&app);
    for corner in [DVec3::new(x0, y0, 0.0), DVec3::new(x1, y1, 0.0)] {
        hover(&mut app, corner);
        let p = screen(&app, corner);
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(Point::new(
            p.x + 3.0,
            p.y - 2.0,
        ))));
        let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    }
    let lines: Vec<[f64; 4]> = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Line(line) => Some([line.start.x, line.start.y, line.end.x, line.end.y]),
            _ => None,
        })
        .collect();
    assert_eq!(lines, [[x0, y0, x1, y1]]);
}

/// The snap points of the sheet are no object: nothing to pick, nothing in a
/// plot, and none of it in the Model tab.
#[test]
fn the_sheet_is_neither_picked_nor_plotted_nor_in_the_model() {
    let mut app = layout();
    let i = app.active_tab;
    let edge = |wires: &[crate::scene::WireModel]| {
        wires.iter().any(|wire| wire.name == "paper_sheet_edge")
    };
    assert!(edge(&app.tabs[i].scene.hit_test_wires().wires));
    assert!(app.tabs[i]
        .scene
        .hit_test_wires()
        .handles()
        .all(|handle| handle != Handle::NULL));
    let plotted =
        crate::app::update::file::plot::plot_scene_content(&app.tabs[i].scene, false, None);
    assert!(plotted
        .wires
        .iter()
        .all(|wire| wire.name != "paper_sheet_edge"));
    app.tabs[i].scene.set_current_layout("Model".into());
    assert!(!edge(&app.tabs[i].scene.hit_test_wires().wires));
}

/// A line that ends on the corner of the sheet is what the snap there names, so
/// that a dimension follows it.
#[test]
fn an_object_on_the_corner_of_the_sheet_stays_the_source_of_the_snap() {
    let mut app = layout();
    let i = app.active_tab;
    let (_, (x1, y1)) = sheet(&app);
    let line = Line::from_coords(x1 - 50.0, y1 - 30.0, 0.0, x1, y1, 0.0);
    let handle = app.tabs[i].scene.add_entity(EntityType::Line(line));
    let _ = app.run_command_line("LINE");
    let corner = DVec3::new(x1, y1, 0.0);
    for pass in ["first", "held"] {
        let hit = hover(&mut app, corner).expect("the end of the line");
        assert_eq!(hit.source_handle(), Some(handle), "{pass}");
    }
}
