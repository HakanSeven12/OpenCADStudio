//! Lengthen from a line end's grip menu starts at zero: the menu was opened
//! with the cursor a few pixels off the grip, and that offset must not
//! become the first lengthen (#337). The tangent at a spline's end follows
//! the cursor from the same menu (discussion 6222).

use crate::app::{Message, OpenCADStudio};
use crate::entities::traits::Grippable;
use crate::scene::model::object::GripMenuAction;
use crate::ui::messages::GripMsg;
use document::entities::Line;
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;

#[test]
fn lengthen_from_the_grip_menu_measures_from_the_grip_not_the_cursor() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let mut line = Line::new();
    line.start = Vector3::new(0.0, 0.0, 0.0);
    line.end = Vector3::new(5.0, 8.66, 0.0);
    let handle = app.tabs[i].scene.add_entity(EntityType::Line(line.clone()));
    let _ = app.run_command_line("ZOOM W -20,-20 20,20");
    app.tabs[i].scene.session.selection_set.selected.insert(handle);
    app.refresh_selected_grips();
    // The end grip, and the cursor where the menu was opened: a hair off it.
    let end = app.tabs[i]
        .selected_grips
        .iter()
        .find(|g| (g.world - DVec3::new(5.0, 8.66, 0.0)).length() < 1e-6)
        .expect("the end grip")
        .clone();
    app.tabs[i].last_cursor_world = end.world + DVec3::new(0.02, 0.01, 0.0);
    let items = line.grip_menu(end.id);
    let index = items
        .iter()
        .position(|item| item.action == GripMenuAction::Lengthen)
        .expect("the end grip offers Lengthen");
    app.grip_edit.grip_popup = Some(crate::app::GripPopup {
        handle,
        grip_id: end.id,
        anchor: iced::Point::ORIGIN,
        items,
        selected: index,
        pinned: true,
    });
    let _ = app.update(Message::Grip(GripMsg::MenuPick(index)));
    assert!(app.tabs[i].active_grip.is_some(), "Lengthen is running");
    assert!(
        (app.tabs[i].last_cursor_world - end.world).length() < 1e-9,
        "the value starts from the grip itself"
    );
}

/// The first and the last fit point of an open spline turn their tangent with
/// the cursor; one click sets it, and one undo takes it back.
#[test]
fn a_splines_end_tangents_follow_the_cursor_from_the_grip_menu() {
    let points = [(0.0, 0.0), (5.0, 5.0), (10.0, 0.0)].map(|(x, y)| Vector3::new(x, y, 0.0));
    for (id, at, start, end) in [
        (0, (-5.0, 0.0), Vector3::new(-1.0, 0.0, 0.0), Vector3::ZERO),
        (2, (10.0, 6.0), Vector3::ZERO, Vector3::new(0.0, 1.0, 0.0)),
    ] {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
        let spline = document::entities::Spline { degree: 3, fit_points: points.to_vec(), ..Default::default() };
        let tangent = |spline: &document::entities::Spline, id| {
            spline.grip_menu(id).iter().any(|item| item.action == GripMenuAction::TangentDirection)
        };
        assert!(!tangent(&spline, 1), "a point between has no tangent");
        let mut closed = spline.clone();
        closed.flags.closed = true;
        assert!(!tangent(&closed, id));
        let handle = app.tabs[i].scene.add_entity(EntityType::Spline(Box::new(spline.clone())));
        let _ = app.run_command_line("ZOOM W -20,-20 20,20");
        app.tabs[i].scene.session.selection_set.selected.insert(handle);
        app.refresh_selected_grips();
        let items = spline.grip_menu(id);
        let index = items.iter().position(|item| item.action == GripMenuAction::TangentDirection).expect("Tangent Direction");
        app.grip_edit.grip_popup =
            Some(crate::app::GripPopup { handle, grip_id: id, anchor: iced::Point::ORIGIN, items, selected: index, pinned: true });
        let _ = app.update(Message::Grip(GripMsg::MenuPick(index)));
        assert!(app.tabs[i].active_grip.is_some());
        crate::app::hatch_tab_tests::click(&mut app, at.0, at.1);
        assert!(app.tabs[i].active_grip.is_none(), "one click sets it");
        let now = |app: &OpenCADStudio| match app.tabs[i].scene.session.document.get_entity(handle) {
            Some(EntityType::Spline(s)) => (s.begin_tangent, s.end_tangent, s.fit_points.clone()),
            other => panic!("{other:?}"),
        };
        let near = |a: Vector3, b: Vector3| (a.x - b.x).abs() + (a.y - b.y).abs() + (a.z - b.z).abs() < 1e-2;
        let (s, e, fit) = now(&app);
        assert!(near(s, start) && near(e, end), "{s:?} {e:?}");
        assert_eq!(fit, points);
        let _ = app.run_command_line("U");
        assert_eq!(now(&app).0, Vector3::ZERO);
        assert_eq!(now(&app).1, Vector3::ZERO);
    }
}

/// Add Fit Point follows the cursor to the next click; Escape leaves the
/// spline as it was, and one undo takes a placed point back.
#[test]
fn a_fit_point_added_from_the_grip_menu_is_placed_with_a_click() {
    let points = [(0.0, 0.0), (5.0, 5.0), (10.0, 0.0)].map(|(x, y)| Vector3::new(x, y, 0.0));
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let spline = document::entities::Spline { degree: 3, fit_points: points.to_vec(), ..Default::default() };
    let handle = app.tabs[i].scene.add_entity(EntityType::Spline(Box::new(spline.clone())));
    let _ = app.run_command_line("ZOOM W -20,-20 20,20");
    app.tabs[i].scene.session.selection_set.selected.insert(handle);
    let fit = |app: &OpenCADStudio| match app.tabs[i].scene.session.document.get_entity(handle) {
        Some(EntityType::Spline(s)) => s.fit_points.clone(),
        other => panic!("{other:?}"),
    };
    let add = |app: &mut OpenCADStudio| {
        app.refresh_selected_grips();
        let items = spline.grip_menu(1);
        let index = items.iter().position(|item| item.action == GripMenuAction::AddFitPoint).expect("Add Fit Point");
        app.grip_edit.grip_popup =
            Some(crate::app::GripPopup { handle, grip_id: 1, anchor: iced::Point::ORIGIN, items, selected: index, pinned: true });
        let _ = app.update(Message::Grip(GripMsg::MenuPick(index)));
        assert!(app.tabs[i].active_grip.is_some(), "the new point follows the cursor");
    };
    add(&mut app);
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
    assert_eq!(fit(&app), points);

    add(&mut app);
    crate::app::hatch_tab_tests::click(&mut app, 8.0, 8.0);
    assert!(app.tabs[i].active_grip.is_none(), "one click places it");
    let now = fit(&app);
    assert_eq!(now.len(), 4);
    assert!((now[2].x - 8.0).abs() + (now[2].y - 8.0).abs() < 1e-2, "{:?}", now[2]);
    let _ = app.run_command_line("U");
    assert_eq!(fit(&app), points);
}
