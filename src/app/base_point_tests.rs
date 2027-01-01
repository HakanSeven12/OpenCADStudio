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

fn hover(app: &mut OpenCADStudio, x: f64, y: f64) {
    let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
    let at = app.tabs[app.active_tab]
        .scene
        .view_state
        .camera
        .borrow()
        .project(glam::DVec3::new(x, y, 0.0), bounds)
        .expect("in view");
    let _ = app.on_viewport_move(iced::Point::new(at.x, at.y));
}

fn click(app: &mut OpenCADStudio, x: f64, y: f64) {
    hover(app, x, y);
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

/// The opposite corner of a rectangle follows the cursor in the commands that
/// ask for one (#6501), at a place where a lock would flatten it.
#[test]
fn ortho_and_polar_leave_a_rectangle_corner_free() {
    for polar in [false, true] {
        let app = || {
            let mut app = square();
            app.drafting_settings.ortho_mode = !polar;
            app.prefs.polar = polar;
            app
        };
        let free = |app: &mut OpenCADStudio, what: &str| {
            hover(app, 20.0, 2.0);
            assert!(app.tabs[app.active_tab].active_cmd.is_some(), "{what} asks for the corner");
            let corner = app.tabs[app.active_tab].last_cursor_world;
            let near = (corner.x - 20.0).abs() < 0.2 && (corner.y - 2.0).abs() < 0.2;
            assert!(near, "{what}, polar {polar}: {corner:?} {}", app.command_line.history_plain_text());
        };

        for command in ["LIMITS", "PLANESURF", "TOPOGRID", "-HYPERLINK I A"] {
            let mut app = app();
            let mut words = command.split(' ');
            let _ = app.dispatch_command(words.next().expect("a name"));
            for word in words {
                let _ = app.update(Message::CommandInput(word.to_string()));
                let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            }
            click(&mut app, 1.0, 1.0);
            free(&mut app, command);
        }

        // XCLIP by itself, and as CLIP runs it.
        use crate::modules::insert::xclip::{ClipCommand, XclipCommand};
        let insert = || EntityType::Insert(Box::new(document::entities::Insert::new("B", document::types::Vector3::ZERO)));
        for clip in [false, true] {
            let mut app = app();
            let i = app.active_tab;
            let handle = app.tabs[i].scene.add_entity(insert());
            let mut command: Box<dyn crate::command::CadCommand> = if clip {
                let mut command = ClipCommand::new();
                crate::command::CadCommand::pick_injection_mut(&mut command)
                    .expect("takes the object")
                    .inject_picked_entity(insert());
                let _ = crate::command::CadCommand::on_entity_pick(&mut command, handle, glam::DVec3::ZERO);
                Box::new(command)
            } else {
                Box::new(XclipCommand::for_inserts(vec![handle], false))
            };
            let _ = command.on_text_input("N");
            let _ = command.on_text_input("R");
            app.tabs[i].active_cmd = Some(command);
            click(&mut app, 1.0, 1.0);
            free(&mut app, if clip { "CLIP" } else { "XCLIP" });
        }
    }
}
