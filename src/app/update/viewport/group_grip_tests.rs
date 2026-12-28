//! The centre grip of a group picked whole: a click makes it hot, the next one
//! places the group, and its edit modes work on every member.

use super::*;
use crate::app::OpenCADStudio;
use crate::ui::command_line::CommandLineMsg;
use document::entities::{Circle, Line};
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;

fn screen(app: &OpenCADStudio, world: DVec3) -> Point {
    let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
    let camera = app.tabs[app.active_tab].scene.view_state.camera.borrow();
    let at = camera.project(world, bounds).unwrap();
    Point::new(at.x, at.y)
}

fn click(app: &mut OpenCADStudio, p: Point) {
    let i = app.active_tab;
    let _ = app.on_viewport_move(p);
    app.tabs[i].scene.selection.borrow_mut().input.last_move_pos = Some(p);
    let _ = app.on_viewport_left_press();
    let _ = app.on_viewport_left_release();
}

/// A line (0,0)-(100,0) and a circle at (50,60), radius 10, in one group that
/// is picked. The group's centre is (50, 35).
fn picked_group(mode: i16) -> (OpenCADStudio, [Handle; 2]) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.snapper.snap_enabled = false;
    app.prefs.group_display_mode = mode;
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let line = scene.add_entity(EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 100.0, 0.0, 0.0)));
    let circle = Circle::from_center_radius(Vector3::new(50.0, 60.0, 0.0), 10.0);
    let circle = scene.add_entity(EntityType::Circle(circle));
    scene.create_group("G".to_string(), vec![line, circle]);
    let _ = app.run_command_line("ZOOM W -50,-150 350,150");
    app.tabs[i].scene.select_entities(&[line, circle]);
    app.refresh_selected_grips();
    (app, [line, circle])
}

fn shape(app: &OpenCADStudio, [line, circle]: [Handle; 2]) -> (DVec3, DVec3, DVec3, f64) {
    let point = |v: Vector3| DVec3::new(v.x, v.y, v.z);
    let document = &app.tabs[app.active_tab].scene.session.document;
    match (document.get_entity(line), document.get_entity(circle)) {
        (Some(EntityType::Line(l)), Some(EntityType::Circle(c))) => {
            (point(l.start), point(l.end), point(c.center), c.radius)
        }
        other => panic!("{other:?}"),
    }
}

fn near(a: DVec3, b: DVec3) -> bool {
    a.distance(b) < 0.6
}

const CENTRE: DVec3 = DVec3::new(50.0, 35.0, 0.0);

#[test]
fn the_centre_grip_moves_the_group() {
    for mode in [1, 2] {
        let (mut app, members) = picked_group(mode);
        let i = app.active_tab;
        let before = shape(&app, members);
        let at = screen(&app, CENTRE);
        click(&mut app, at);
        assert!(app.tabs[i].active_grip.is_some(), "mode {mode}: the centre grip is hot");
        let to = screen(&app, CENTRE + DVec3::new(30.0, 20.0, 0.0));
        click(&mut app, to);
        assert!(app.tabs[i].active_grip.is_none(), "mode {mode}: placed");
        let after = shape(&app, members);
        let moved = DVec3::new(30.0, 20.0, 0.0);
        assert!(near(after.0, before.0 + moved) && near(after.2, before.2 + moved), "{mode} {after:?}");
        app.undo_active_tab();
        assert_eq!(shape(&app, members), before);
    }
}

#[test]
fn the_centre_grip_steps_through_the_edit_modes() {
    let (mut app, members) = picked_group(1);
    let i = app.active_tab;
    let before = shape(&app, members);
    let at = screen(&app, CENTRE);
    click(&mut app, at);
    for expected in ["MOVE", "ROTATE", "SCALE", "MIRROR"] {
        let _ = app.update(crate::app::Message::CommandLine(CommandLineMsg::Space));
        let name = app.tabs[i].active_cmd.as_ref().map(|command| command.name());
        assert_eq!(name, Some(expected));
    }
    let _ = app.update(crate::app::Message::CommandLine(CommandLineMsg::Space));
    assert!(app.tabs[i].active_grip.is_some(), "hot again");
    assert_eq!(shape(&app, members), before);

    // Each mode works on the whole group, round its centre.
    let _ = app.update(crate::app::Message::CommandLine(CommandLineMsg::Space));
    let _ = app.update(crate::app::Message::CommandLine(CommandLineMsg::Space));
    let _ = app.feed_command(crate::command::StepInput::Text("90".into()));
    let turned = shape(&app, members);
    assert!(near(turned.0, DVec3::new(85.0, -15.0, 0.0)), "{turned:?}");
    assert!(near(turned.2, DVec3::new(25.0, 35.0, 0.0)), "{turned:?}");
}
