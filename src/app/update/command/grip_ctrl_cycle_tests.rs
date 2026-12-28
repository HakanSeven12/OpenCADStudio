use super::*;

use crate::app::{Message, OpenCADStudio};
use crate::scene::model::object::GripMenuAction;
use document::entities::LwPolyline;
use document::types::Vector2;
use document::{EntityType, Handle};
use glam::DVec3;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::HistoryMsg;

fn app_with_polyline() -> (OpenCADStudio, usize, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let polyline = LwPolyline::from_points(vec![
        Vector2::new(0.0, 0.0),
        Vector2::new(10.0, 0.0),
        Vector2::new(10.0, 10.0),
    ]);
    let handle = app.tabs[i]
        .scene
        .add_entity(EntityType::LwPolyline(polyline));
    app.tabs[i].scene.session.selection_set.selected.insert(handle);
    app.refresh_selected_grips();
    (app, i, handle)
}

fn pick_up(app: &mut OpenCADStudio, i: usize, handle: Handle, grip_id: usize, at: DVec3) {
    let edit = app.grip_edit_for_hit(i, handle, grip_id, false, at);
    app.tabs[i].active_grip = Some(edit);
}

fn press_ctrl(app: &mut OpenCADStudio) {
    let _ = app.update(Message::SetModifiers {
        shift: false,
        ctrl: true,
        alt: false,
    });
    let _ = app.update(Message::SetModifiers {
        shift: false,
        ctrl: false,
        alt: false,
    });
}

fn polyline(app: &OpenCADStudio, i: usize, handle: Handle) -> LwPolyline {
    match app.tabs[i].scene.session.document.get_entity(handle) {
        Some(EntityType::LwPolyline(polyline)) => polyline.clone(),
        other => panic!("expected a polyline, found {other:?}"),
    }
}

#[test]
fn ctrl_cycles_a_vertex_grip_and_a_full_turn_changes_nothing() {
    let (mut app, i, handle) = app_with_polyline();
    let dirty = app.tabs[i].dirty;
    pick_up(&mut app, i, handle, 1, DVec3::new(10.0, 0.0, 0.0));

    press_ctrl(&mut app);
    assert_eq!(
        polyline(&app, i, handle).vertices.len(),
        4,
        "Add Vertex is provisional"
    );
    assert_eq!(app.grip_ctrl_one_shot(i), None);
    assert_eq!(
        app.tabs[i].active_grip.as_ref().map(|grip| grip.grip_id),
        Some(2)
    );

    press_ctrl(&mut app);
    assert_eq!(
        polyline(&app, i, handle).vertices.len(),
        3,
        "Add Vertex left behind"
    );
    assert_eq!(
        app.grip_ctrl_one_shot(i),
        Some(GripMenuAction::RemoveVertex)
    );

    press_ctrl(&mut app);
    assert_eq!(polyline(&app, i, handle).vertices.len(), 3);
    assert_eq!(app.grip_ctrl_one_shot(i), None);
    assert_eq!(
        app.tabs[i].active_grip.as_ref().map(|grip| grip.grip_id),
        Some(1)
    );
    assert_eq!(
        app.tabs[i].dirty, dirty,
        "a full turn leaves the drawing clean"
    );
}

#[test]
fn the_click_after_ctrl_removes_the_vertex_as_one_undo_step() {
    let (mut app, i, handle) = app_with_polyline();
    pick_up(&mut app, i, handle, 1, DVec3::new(10.0, 0.0, 0.0));
    press_ctrl(&mut app);
    press_ctrl(&mut app);

    // The cursor has nothing to place while the removal waits for a click.
    let _ = app.update(Message::Viewport(ViewportMsg::Move(iced::Point::new(50.0, 50.0))));
    assert_eq!(
        polyline(&app, i, handle).vertices[1].location,
        Vector2::new(10.0, 0.0)
    );

    let _ = app.on_viewport_left_release();
    assert_eq!(polyline(&app, i, handle).vertices.len(), 2);
    assert!(app.tabs[i].active_grip.is_none());
    assert!(app.grip_edit.grip_ctrl_cycle.is_none());

    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(polyline(&app, i, handle).vertices.len(), 3);
}

#[test]
fn ctrl_cycles_a_midpoint_grip_through_add_vertex_and_arc() {
    let (mut app, i, handle) = app_with_polyline();
    // Grips 0..3 are the vertices; grip 3 is the first segment's midpoint.
    pick_up(&mut app, i, handle, 3, DVec3::new(5.0, 0.0, 0.0));

    press_ctrl(&mut app);
    assert_eq!(polyline(&app, i, handle).vertices.len(), 4);

    press_ctrl(&mut app);
    let arc = polyline(&app, i, handle);
    assert_eq!(arc.vertices.len(), 3);
    assert!(
        arc.vertices[0].bulge.abs() > 1e-9,
        "the segment is an arc while placing"
    );

    press_ctrl(&mut app);
    let back = polyline(&app, i, handle);
    assert_eq!(back.vertices.len(), 3);
    assert_eq!(
        back.vertices[0].bulge, 0.0,
        "leaving the stage restores the line"
    );
}

#[test]
fn escape_during_the_cycle_restores_the_polyline() {
    let (mut app, i, handle) = app_with_polyline();
    pick_up(&mut app, i, handle, 1, DVec3::new(10.0, 0.0, 0.0));
    press_ctrl(&mut app);
    assert!(app.cancel_active_grip_edit());
    assert_eq!(polyline(&app, i, handle).vertices.len(), 3);
    assert!(app.tabs[i].active_grip.is_none());
    assert!(app.grip_edit.grip_ctrl_cycle.is_none());
}

#[test]
fn ctrl_leaves_other_grips_alone() {
    use document::entities::Line;
    use document::types::Vector3;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let line = Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    let handle = app.tabs[i].scene.add_entity(EntityType::Line(line));
    app.tabs[i].scene.session.selection_set.selected.insert(handle);
    app.refresh_selected_grips();
    pick_up(&mut app, i, handle, 0, DVec3::ZERO);
    press_ctrl(&mut app);
    assert!(app.grip_edit.grip_ctrl_cycle.is_none());
    assert_eq!(
        app.tabs[i].active_grip.as_ref().map(|grip| grip.grip_id),
        Some(0)
    );
}

fn app_with_line() -> (OpenCADStudio, usize, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let line = document::entities::Line::from_points(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        document::types::Vector3::new(10.0, 0.0, 0.0),
    );
    let handle = app.tabs[i].scene.add_entity(EntityType::Line(line));
    app.tabs[i].scene.session.selection_set.selected.insert(handle);
    app.refresh_selected_grips();
    (app, i, handle)
}

fn command_name(app: &OpenCADStudio, i: usize) -> Option<&'static str> {
    app.tabs[i].active_cmd.as_ref().map(|cmd| cmd.name())
}

#[test]
fn space_steps_a_hot_grip_through_its_modes_and_back_to_stretch() {
    use crate::ui::command_line::CommandLineMsg;
    let (mut app, i, handle) = app_with_line();
    let before = app.tabs[i].scene.session.document.get_entity(handle).cloned();
    pick_up(&mut app, i, handle, 0, DVec3::ZERO);
    for expected in ["MOVE", "ROTATE", "SCALE", "MIRROR"] {
        let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
        assert_eq!(command_name(&app, i), Some(expected));
        assert!(app.tabs[i].active_grip.is_none());
    }
    let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
    assert_eq!(command_name(&app, i), None);
    assert!(app.tabs[i].active_grip.is_some(), "Stretch makes the grip hot again");
    assert_eq!(
        app.tabs[i].scene.session.document.get_entity(handle).cloned(),
        before,
        "a full turn changes nothing"
    );
}

/// With the caret in the command line the space arrives as its text. It used
/// to place the grip, as Enter does (#5060).
#[test]
fn space_in_the_focused_command_line_steps_a_hot_grip_too() {
    let (mut app, i, handle) = app_with_line();
    pick_up(&mut app, i, handle, 0, DVec3::ZERO);
    for expected in ["MOVE", "ROTATE", "SCALE", "MIRROR"] {
        let _ = app.update(Message::CommandInput(" ".into()));
        assert_eq!(command_name(&app, i), Some(expected));
        assert!(app.command_line.input.is_empty());
    }
    let _ = app.update(Message::CommandInput(" ".into()));
    assert_eq!(command_name(&app, i), None);
    assert!(app.tabs[i].active_grip.is_some(), "hot again in Stretch");
}

/// SPACE bound to FINALIZE steps the mode too, with the caret in the command
/// line (where the space arrives as text first) and without it. It placed the
/// grip (#5060).
#[test]
fn space_bound_to_finalize_steps_a_hot_grip_too() {
    use crate::ui::command_line::CommandLineMsg;
    use crate::ui::window::shortcuts::ShortcutMsg;
    for focused in [false, true] {
        for circle in [false, true] {
            let (mut app, i, handle) = if circle { app_with_circle() } else { app_with_line() };
            app.shortcut_editor
                .shortcut_bindings
                .insert("SPACE".to_string(), "FINALIZE".to_string());
            let before = app.tabs[i].scene.session.document.get_entity(handle).cloned();
            if circle {
                pick_up(&mut app, i, handle, 1, DVec3::new(5.0, 0.0, 0.0));
            } else {
                pick_up(&mut app, i, handle, 0, DVec3::ZERO);
            }
            for expected in [Some("MOVE"), Some("ROTATE"), Some("SCALE"), Some("MIRROR"), None] {
                let _ = if focused {
                    // What the field's text and the key's probe leave.
                    app.command_line.input = " ".into();
                    if app.tabs[i].active_grip.is_some() {
                        if let Some(field) = app.tabs[i].dyn_fields.first_mut() {
                            field.buffer = Some(" ".into());
                        }
                    }
                    app.update(Message::CommandLine(CommandLineMsg::SpaceResolved))
                } else {
                    app.update(Message::Shortcut(ShortcutMsg::Pressed("SPACE".into())))
                };
                assert_eq!(command_name(&app, i), expected, "focused {focused}, circle {circle}");
                assert!(app.command_line.input.is_empty());
            }
            assert!(app.tabs[i].active_grip.is_some(), "hot again");
            assert_eq!(app.tabs[i].scene.session.document.get_entity(handle).cloned(), before);
        }
    }
}

/// The letters of a mode work at a circle's quadrant as at any other grip.
#[test]
fn typed_modes_at_the_quadrant_grip_of_a_circle() {
    use crate::ui::command_line::CommandLineMsg;
    let (mut app, i, handle) = app_with_circle();
    for (word, expected) in [("MO", "MOVE"), ("RO", "ROTATE"), ("SC", "SCALE"), ("MI", "MIRROR")] {
        pick_up(&mut app, i, handle, 1, DVec3::new(5.0, 0.0, 0.0));
        let _ = app.update(Message::CommandInput(word.into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert_eq!(command_name(&app, i), Some(expected));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        app.refresh_selected_grips();
    }
}

fn app_with_circle() -> (OpenCADStudio, usize, Handle) {
    let (mut app, i, _) = app_with_line();
    let circle = document::entities::Circle::from_center_radius(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        5.0,
    );
    let handle = app.tabs[i].scene.add_entity(EntityType::Circle(circle));
    app.tabs[i].scene.session.selection_set.selected = [handle].into_iter().collect();
    app.refresh_selected_grips();
    (app, i, handle)
}

/// A circle's quadrant grip starts in Radius, and steps on from there.
#[test]
fn space_steps_the_quadrant_grip_of_a_circle() {
    use crate::ui::command_line::CommandLineMsg;
    let (mut app, i, _) = app_with_line();
    let circle = document::entities::Circle::from_center_radius(
        document::types::Vector3::new(0.0, 0.0, 0.0),
        5.0,
    );
    let handle = app.tabs[i].scene.add_entity(EntityType::Circle(circle));
    app.tabs[i].scene.session.selection_set.selected = [handle].into_iter().collect();
    app.refresh_selected_grips();
    let before = app.tabs[i].scene.session.document.get_entity(handle).cloned();
    pick_up(&mut app, i, handle, 1, DVec3::new(5.0, 0.0, 0.0));
    let mode = |app: &OpenCADStudio| app.tabs[i].active_grip.as_ref().map(|grip| grip.mode);
    assert_eq!(mode(&app), Some(GripEditMode::Radius));
    for expected in ["MOVE", "ROTATE", "SCALE", "MIRROR"] {
        let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
        assert_eq!(command_name(&app, i), Some(expected));
    }
    let _ = app.update(Message::CommandLine(CommandLineMsg::Space));
    assert_eq!(mode(&app), Some(GripEditMode::Radius));
    assert_eq!(app.tabs[i].scene.session.document.get_entity(handle).cloned(), before);
}

#[test]
fn typed_keywords_and_ctrl_at_a_hot_grip() {
    use crate::ui::command_line::CommandLineMsg;
    let (mut app, i, handle) = app_with_line();
    pick_up(&mut app, i, handle, 0, DVec3::ZERO);
    app.command_line.input = "c".into();
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    assert!(app.tabs[i].grip_copy, "C turns Copy on");
    assert_eq!(command_name(&app, i), None, "C is not CIRCLE here");
    press_ctrl(&mut app);
    assert!(!app.tabs[i].grip_copy, "Ctrl turns it off again");
    app.command_line.input = "ro".into();
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    assert_eq!(command_name(&app, i), Some("ROTATE"));
}
