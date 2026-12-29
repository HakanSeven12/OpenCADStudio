use super::*;

mod hatch_double_click_tests {
use crate::app::{Message, OpenCADStudio};
use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
use document::types::Vector2;
use crate::ui::messages::ViewportMsg;
use crate::ui::command_line::CommandLineMsg;

/// A solid hatch over (0,0)–(10,10), and the window point at its centre.
fn app_with_hatch() -> (OpenCADStudio, document::Handle, iced::Point, iced::Point) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    let handle = app.tabs[i]
        .scene
        .add_entity(document::EntityType::Hatch(Box::new(hatch)));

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
        .view_state.camera
        .borrow()
        .project(glam::DVec3::new(5.0, 5.0, 0.0), bounds)
        .unwrap();
    let cursor_local = iced::Point::new(inside.x, inside.y);
    let cursor = iced::Point::new(tile.x + cursor_local.x, tile.y + cursor_local.y);
    (app, handle, cursor, cursor_local)
}

fn click(app: &mut OpenCADStudio, cursor: iced::Point) {
    let _ = app.update(Message::Viewport(ViewportMsg::Move(cursor)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(cursor)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
}

/// Double-clicking inside a hatch's fill selects it and starts HATCHEDIT
/// on it. A hatch has no boundary wire, so the double-click must pick it
/// by its fill, as a single click does; before, nothing happened.
#[test]
fn double_clicking_a_hatch_starts_hatchedit_on_it() {
    let (mut app, handle, cursor, _cursor_local) = app_with_hatch();
    let i = app.active_tab;
    // The first click of the pair, at the same spot. A time still to come
    // counts as just now, however long a busy machine takes for the second.
    app.point_input.last_vp_click_time =
        Some(std::time::Instant::now() + std::time::Duration::from_secs(600));
    app.point_input.last_vp_click_pos = Some(cursor);
    click(&mut app, cursor);

    let command = app.tabs[i].active_cmd.as_ref().map(|cmd| cmd.name());
    assert_eq!(command, Some("HATCHEDIT"));
    assert_eq!(app.tabs[i].selected_handle, Some(handle));
    // Selected first, HATCHEDIT skipped its pick and edits this hatch.
    assert_eq!(
        app.tabs[i]
            .active_cmd
            .as_ref()
            .map(|cmd| cmd.needs_entity_pick()),
        Some(false)
    );
}

/// With the hatch selected, the right-click menu offers Edit Hatch.
#[test]
fn a_selected_hatch_gets_edit_hatch_in_the_context_menu() {
    use crate::ui::popup::context_menu::MenuContext;
    let (mut app, handle, _, _) = app_with_hatch();
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(handle, true);
    // The menu opens: the selection's object menu is noted then.
    app.note_object_menus();
    assert!(matches!(
        app.context_menu_context(),
        MenuContext::Idle {
            ref object_menus,
            single_block: None,
            single_xref: false,
            ..
        } if object_menus == &["OBJECT_HATCH".to_string()]
    ));
}

/// The menu's Generate Hatch Boundary works on the hatch already selected:
/// one closed polyline round it, and no further pick.
#[test]
fn generate_boundary_from_the_menu_uses_the_selected_hatch() {
    let (mut app, handle, _, _) = app_with_hatch();
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(handle, true);
    let before = app.tabs[i].scene.session.document.entities().count();
    let _ = app.dispatch_command("HATCHGENERATEBOUNDARY");

    assert!(app.tabs[i].active_cmd.is_none(), "asks for nothing more");
    let document = &app.tabs[i].scene.session.document;
    assert_eq!(document.entities().count(), before + 1);
    assert!(
        document
            .entities()
            .any(|e| matches!(e, document::EntityType::LwPolyline(p) if p.is_closed)),
        "a closed polyline round the hatch"
    );
}

/// HATCHEDIT started with nothing selected picks a hatch by clicking
/// inside its fill; before, its pick only hit wires and no hatch could
/// be chosen.
#[test]
fn hatchedit_picks_a_hatch_by_its_fill() {
    let (mut app, _handle, cursor, _) = app_with_hatch();
    let i = app.active_tab;
    let _ = app.dispatch_command("HATCHEDIT");
    let picking = |app: &OpenCADStudio| {
        app.tabs[i]
            .active_cmd
            .as_ref()
            .map(|cmd| (cmd.name(), cmd.needs_entity_pick()))
    };
    assert_eq!(picking(&app), Some(("HATCHEDIT", true)));

    click(&mut app, cursor);
    assert_eq!(picking(&app), Some(("HATCHEDIT", false)), "hatch picked");
}

/// Finding 155 probe: MATCHPROP from one hatch to another by clicking their
/// fills, as a user does. The target takes the source's pattern settings.
#[test]
fn matchprop_by_clicks_copies_a_hatch_pattern_to_another_hatch() {
    let (mut app, target, target_at, _) = app_with_hatch();
    let i = app.active_tab;
    let mut source = Hatch::new();
    source.is_solid = false;
    source.pattern_scale = 3.0;
    source.pattern_angle = 0.7;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[20.0, 0.0], [30.0, 0.0], [30.0, 10.0], [20.0, 10.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    source.paths.push(path);
    let source = app.tabs[i]
        .scene
        .add_entity(document::EntityType::Hatch(Box::new(source)));
    app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(-5.0, -5.0, 0.0),
        glam::DVec3::new(35.0, 15.0, 0.0),
        800.0 / 600.0,
    );
    let tile = app.tabs[i].scene.active_model_tile_bounds(800.0, 600.0);
    let bounds = iced::Rectangle { x: 0.0, y: 0.0, width: tile.width, height: tile.height };
    let at = |app: &OpenCADStudio, x: f64, y: f64| {
        let p = app.tabs[i]
            .scene
            .view_state
            .camera
            .borrow()
            .project(glam::DVec3::new(x, y, 0.0), bounds)
            .unwrap();
        iced::Point::new(tile.x + p.x, tile.y + p.y)
    };
    let _ = target_at;
    let source_at = at(&app, 25.0, 5.0);
    let target_at = at(&app, 5.0, 5.0);
    let started = app.automation_op(r#"{"op":"run","cmd":"MATCHPROP"}"#);
    assert_eq!(started["status"], "waiting_input", "{started}");
    click(&mut app, source_at);
    assert_eq!(
        app.tabs[i].active_cmd.as_ref().map(|c| c.name()),
        Some("MATCHPROP"),
        "still matching after the source pick"
    );
    click(&mut app, target_at);
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    let _ = source;
    let Some(document::EntityType::Hatch(h)) = app.tabs[i].scene.session.document.get_entity(target)
    else {
        panic!("target hatch gone");
    };
    assert!(!h.is_solid, "target still solid");
    assert!((h.pattern_scale - 3.0).abs() < 1e-9, "scale {}", h.pattern_scale);
    assert!((h.pattern_angle - 0.7).abs() < 1e-9, "angle {}", h.pattern_angle);
}

/// HATCHEDIT on a hatch, its Hatch panel's scale edited, then `finish` sent.
fn edit_then(finish: Message) -> (OpenCADStudio, document::Handle) {
    use crate::ui::window::hatch_panel::HatchPanelMsg as M;
    let (mut app, handle, cursor, _) = app_with_hatch();
    let i = app.active_tab;
    app.point_input.last_vp_click_time =
        Some(std::time::Instant::now() + std::time::Duration::from_secs(600));
    app.point_input.last_vp_click_pos = Some(cursor);
    click(&mut app, cursor);
    assert_eq!(app.tabs[i].active_cmd.as_ref().map(|c| c.name()), Some("HATCHEDIT"));
    let _ = app.on_hatch_panel(M::Kind(2));
    let _ = app.on_hatch_panel(M::Pattern("ANSI31".into()));
    let _ = app.update(finish);
    (app, handle)
}

fn is_solid(app: &OpenCADStudio, handle: document::Handle) -> bool {
    let i = app.active_tab;
    match app.tabs[i].scene.session.document.get_entity(handle) {
        Some(document::EntityType::Hatch(h)) => h.is_solid,
        _ => panic!("the hatch"),
    }
}

/// Enter or Space after editing the Hatch panel applies the edits, as OK
/// does; before, it started the command line's pattern prompt.
#[test]
fn enter_or_space_after_panel_edits_applies_them() {
    for finish in [
        Message::CommandLine(CommandLineMsg::Submit),
        Message::CommandLine(CommandLineMsg::Space),
    ] {
        let (app, handle) = edit_then(finish);
        let i = app.active_tab;
        assert!(app.tabs[i].active_cmd.is_none(), "HATCHEDIT ends");
        assert!(!is_solid(&app, handle), "the hatch takes the panel's pattern");
    }
}
}
