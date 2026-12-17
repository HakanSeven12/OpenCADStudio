//! The base point of an edit is a free point: Ortho and Polar have nothing to
//! measure it from, though the selection's clicks are the last points.
use super::{Message, OpenCADStudio};
use crate::ui::command_line::CommandLineMsg;
use document::entities::{EntityType, LwPolyline};
use document::types::Vector2;

/// A closed square, 10 wide, seen from above in an 800 x 600 view.
fn square() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.snapper.snap_enabled = false;
    app.snapper.grid_snap_on = false;
    app.drafting_settings.ortho_mode = false;
    app.prefs.polar = false;
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let mut square = LwPolyline::new();
    for (x, y) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)] {
        square.add_point(Vector2::new(x, y));
    }
    square.is_closed = true;
    app.tabs[i].scene.add_entity(EntityType::LwPolyline(square));
    let _ = app.automation_op(r#"{"op":"run","cmd":"ZOOM W -20,-15 40,30"}"#);
    app
}

fn click(app: &mut OpenCADStudio, x: f64, y: f64) {
    let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
    let at = app.tabs[app.active_tab]
        .scene
        .view_state
        .camera
        .borrow()
        .project(glam::DVec3::new(x, y, 0.0), bounds)
        .expect("in view");
    let _ = app.on_viewport_move(iced::Point::new(at.x, at.y));
    let _ = app.on_viewport_left_press();
    let _ = app.on_viewport_left_release();
}

fn enter(app: &mut OpenCADStudio) {
    let _ = app.update(Message::CommandInput(String::new()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

/// The lowest x of each polyline, in order.
fn left_edges(app: &OpenCADStudio) -> Vec<f64> {
    let mut edges: Vec<f64> = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::LwPolyline(line) => Some(
                line.vertices
                    .iter()
                    .map(|v| v.location.x)
                    .fold(f64::MAX, f64::min),
            ),
            _ => None,
        })
        .collect();
    edges.sort_by(f64::total_cmp);
    edges
}

#[test]
fn ortho_and_polar_leave_the_base_point_where_it_is_clicked() {
    for polar in [false, true] {
        for command in ["STRETCH", "MOVE", "COPY"] {
            let mut app = square();
            app.drafting_settings.ortho_mode = !polar;
            app.prefs.polar = polar;
            let _ = app.dispatch_command(command);
            // A crossing window, its last corner low on the left.
            click(&mut app, 12.0, 12.0);
            click(&mut app, -2.0, -10.0);
            enter(&mut app);
            // Above that corner more than beside it: a lock would be upright.
            click(&mut app, 6.0, 14.0);
            click(&mut app, 11.0, 14.0);
            let edges = left_edges(&app);
            let moved = *edges.last().expect("a square");
            assert!((moved - 5.0).abs() < 0.2, "{command}, polar {polar}: {edges:?} {}", app.command_line.history_plain_text());
        }
    }
}

/// A window corner clicked by mistake and dropped with Enter does not hold
/// the base point either; the point after it is still held by Ortho.
#[test]
fn a_dropped_window_corner_does_not_hold_the_base_point() {
    let mut app = square();
    app.drafting_settings.ortho_mode = true;
    let _ = app.dispatch_command("STRETCH");
    click(&mut app, 12.0, 12.0);
    click(&mut app, -2.0, -10.0);
    click(&mut app, -8.0, -12.0);
    enter(&mut app);
    enter(&mut app);
    click(&mut app, 6.0, 14.0);
    click(&mut app, 11.0, 16.0);
    let edges = left_edges(&app);
    assert!((edges[0] - 5.0).abs() < 0.2, "{edges:?} {}", app.command_line.history_plain_text());
    let low = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            EntityType::LwPolyline(line) => Some(
                line.vertices
                    .iter()
                    .map(|v| v.location.y)
                    .fold(f64::MAX, f64::min),
            ),
            _ => None,
        });
    assert!(low.is_some_and(|y| y.abs() < 1e-6), "Ortho holds the new point: {low:?}");
}
