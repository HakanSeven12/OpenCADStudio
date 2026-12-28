use super::*;

/// Tests for a double click that opens no editor: the entity the
/// double click resolved reaches the loaded plugins once as an
/// `EntityActivated` notification (notification gate: only endpoints whose
/// manifest declares the gate version receive it). A double click that
/// starts a command or takes an editor never sends it.
mod entity_activated_tests {
use crate::app::{Message, OpenCADStudio};
use crate::plugin::v4_support::take_test_dispatch_log;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::ViewportMsg;

/// A COGO point at (5,5) on layer 0, and the screen point that lands on
/// it. The camera fits a tenth-of-a-unit window, so the default point
/// style's marker (2.5 mm) spans a pickable number of pixels and the
/// double-click pick resolves the point the way a click does.
fn app_with_point() -> (OpenCADStudio, document::Handle, iced::Point) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let handle = {
        let doc = &mut app.tabs[i].scene.session.document;
        document::classes::aec::civil::add_cogo_point(
            doc,
            Some(1),
            document::types::Vector3::new(5.0, 5.0, 0.0),
            None,
            None,
            None,
        )
        .unwrap()
    };
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(4.9, 4.9, 0.0),
        glam::DVec3::new(5.1, 5.1, 0.0),
        800.0 / 600.0,
    );
    let tile = app.tabs[i].scene.active_model_tile_bounds(800.0, 600.0);
    let bounds = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: tile.width,
        height: tile.height,
    };
    let inside = app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow()
        .project(glam::DVec3::new(5.0, 5.0, 0.0), bounds)
        .unwrap();
    let cursor = iced::Point::new(tile.x + inside.x, tile.y + inside.y);
    (app, handle, cursor)
}

fn click(app: &mut OpenCADStudio, cursor: iced::Point) {
    let _ = app.update(Message::Viewport(ViewportMsg::Move(cursor)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(cursor)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
}

fn set_double_click_window(app: &mut OpenCADStudio, cursor: iced::Point) {
    // The first click of the pair, at the same spot. A time still to come
    // counts as just now, however long a busy machine takes for the second.
    app.point_input.last_vp_click_time =
        Some(std::time::Instant::now() + std::time::Duration::from_secs(600));
    app.point_input.last_vp_click_pos = Some(cursor);
}

fn activations(log: &[String]) -> Vec<String> {
    log.iter()
        .filter(|entry| entry.starts_with("EntityActivated"))
        .cloned()
        .collect()
}

/// A double click on a COGO point — a kind no host editor answers —
/// starts no command, edits no table cell, and reaches the plugins as
/// exactly one activation with the registry's kind id.
#[test]
fn a_double_click_on_a_cogo_point_reaches_the_plugin_with_its_kind() {
    let (mut app, handle, cursor) = app_with_point();
    let i = app.active_tab;
    set_double_click_window(&mut app, cursor);
    click(&mut app, cursor);

    // The double click starts no command: the activation is the sole
    // report, one announcement per qualifying double click.
    assert!(
        app.tabs[i].active_cmd.is_none(),
        "the double click starts no command on a COGO point"
    );
    let seen = activations(&take_test_dispatch_log());
    assert_eq!(
        seen,
        vec![format!(
            "EntityActivated({}, {:X}, cogo_point)",
            app.tabs[i].id,
            handle.value()
        )],
        "the activation carries the tab, the handle and the registry kind"
    );
}

/// The cancel key (Escape) and the copy shortcut (Ctrl+C) deliver no
/// entity activation of their own — the activation is a one-shot report
/// of a double click, with no host state behind it — so a bare press
/// announces none, and after a qualifying double click the steps cancel
/// nothing and announce nothing further.
#[test]
fn a_ctrl_c_press_delivers_no_entity_activation_and_cancels_nothing() {
    // A press with no double click before it announces nothing.
    let (mut app, _handle, _cursor) = app_with_point();
    let _ = app.run_shortcut("CTRL+C");
    assert!(
        activations(&take_test_dispatch_log()).is_empty(),
        "a bare Ctrl+C press announces no activation"
    );
    // A fresh drawing: the double click announces the point exactly once,
    // and the steps after it — the cancel key (Escape), then the copy
    // shortcut — have nothing to cancel and announce none.
    let (mut app, _handle, cursor) = app_with_point();
    set_double_click_window(&mut app, cursor);
    click(&mut app, cursor);
    let after_the_click = activations(&take_test_dispatch_log());
    assert_eq!(
        after_the_click.len(),
        1,
        "the double click announces the point once: {after_the_click:?}"
    );
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(
        activations(&take_test_dispatch_log()).is_empty(),
        "the cancel key after the activation delivers none"
    );
    let _ = app.run_shortcut("CTRL+C");
    assert!(
        activations(&take_test_dispatch_log()).is_empty(),
        "the copy press after the activation delivers none and cancels nothing"
    );
}

/// A double click on an entity the registry holds no kind for — a plain
/// line — reports the activation with the `unknown` kind, the only kind
/// text the registry's lookup leaves empty.
#[test]
fn a_double_click_on_an_unregistered_entity_reports_the_unknown_kind() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let handle = app.tabs[i].scene.add_entity(document::EntityType::Line(
        document::entities::Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(10.0, 0.0, 0.0),
        ),
    ));
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(-5.0, -5.0, 0.0),
        glam::DVec3::new(15.0, 15.0, 0.0),
        800.0 / 600.0,
    );
    let tile = app.tabs[i].scene.active_model_tile_bounds(800.0, 600.0);
    let bounds = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: tile.width,
        height: tile.height,
    };
    let inside = app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow()
        .project(glam::DVec3::new(5.0, 0.0, 0.0), bounds)
        .unwrap();
    let cursor = iced::Point::new(tile.x + inside.x, tile.y + inside.y);
    set_double_click_window(&mut app, cursor);
    click(&mut app, cursor);

    let seen = activations(&take_test_dispatch_log());
    assert_eq!(
        seen,
        vec![format!(
            "EntityActivated({}, {:X}, unknown)",
            app.tabs[i].id,
            handle.value()
        )],
        "an unregistered kind reports unknown"
    );
}
}
