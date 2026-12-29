//! VPAREAS: the switch, the View menu's state and the double-click.

use crate::app::OpenCADStudio;
use crate::scene::ChangeKind;
use document::entities::Viewport;
use document::types::Vector3;
use document::EntityType;

fn fresh_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

/// The layout `A-101` with one 1:50 viewport that shows the model from
/// (0, 0) to (10000, 5000); `view_direction` sets its view.
fn add_area(app: &mut OpenCADStudio, view_direction: Vector3) {
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.add_layout("A-101").expect("the layout is made");
    let mut viewport = Viewport::new();
    viewport.center = Vector3::new(100.0, 100.0, 0.0);
    viewport.width = 200.0;
    viewport.height = 100.0;
    viewport.view_target = Vector3::new(5000.0, 2500.0, 0.0);
    viewport.view_height = 5000.0;
    viewport.view_direction = view_direction;
    let handle = scene
        .session
        .document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "A-101")
        .expect("the layout takes the viewport");
    scene.bump_entities(&[(handle, ChangeKind::Added)]);
}

fn said(app: &OpenCADStudio) -> String {
    app.command_line.history_plain_text()
}

#[test]
fn vpareas_switches_the_setting_and_every_tab() {
    let mut app = fresh_app();
    add_area(&mut app, Vector3::UNIT_Z);
    let _ = app.run_command_line("VPAREAS");
    assert!(app.prefs.viewport_areas, "VPAREAS turns the setting on");
    assert!(
        app.tabs
            .iter()
            .filter(|t| !t.is_start)
            .all(|t| t.scene.display_settings.viewport_areas),
        "every drawing follows the setting"
    );
    assert!(said(&app).contains("VPAREAS: on."), "{}", said(&app));
    let _ = app.run_command_line("VPAREAS");
    assert!(!app.prefs.viewport_areas, "a second VPAREAS turns it off");
    assert!(
        app.tabs
            .iter()
            .all(|t| !t.scene.display_settings.viewport_areas),
        "every drawing follows the setting"
    );
}

#[test]
fn vpareas_with_no_area_says_so() {
    let mut app = fresh_app();
    let _ = app.run_command_line("VPAREAS");
    assert!(app.prefs.viewport_areas, "the setting changes all the same");
    assert!(
        said(&app).contains("No layout viewport has an area to show."),
        "{}",
        said(&app)
    );
}

#[test]
fn the_view_menu_grays_out_viewport_areas_with_nothing_to_show() {
    let mut app = fresh_app();
    add_area(&mut app, Vector3::new(1.0, 0.0, 0.0));
    assert!(
        app.menu_state().disabled.contains(&"VPAREAS"),
        "an elevation viewport has no area to show"
    );
    let mut app = fresh_app();
    add_area(&mut app, Vector3::UNIT_Z);
    let state = app.menu_state();
    assert!(
        !state.disabled.contains(&"VPAREAS"),
        "a plan viewport has an area"
    );
    assert!(!state.checked.contains(&"VPAREAS"), "off by default");
    app.set_viewport_areas(true);
    assert!(
        app.menu_state().checked.contains(&"VPAREAS"),
        "checked when on"
    );
}

#[test]
fn the_keyboard_menu_follows_the_menu_state() {
    let app = fresh_app();
    let (view, _) = crate::ui::menu_bar::menu_for_letter('V', false).expect("the View menu");
    let item = |state: &crate::ui::menu_bar::MenuState| {
        let menu = crate::ui::menu_bar::keyboard_menu(view, &app.command_aliases, state, None)
            .expect("the menu");
        menu.rows
            .into_iter()
            .find_map(|row| match row {
                crate::ui::popup::context_menu::MenuRow::Item(item)
                    if item.label == "Viewport Areas" =>
                {
                    Some(item)
                }
                _ => None,
            })
            .expect("the View menu lists Viewport Areas")
    };
    let mut state = crate::ui::menu_bar::MenuState::default();
    assert!(item(&state).enabled && !item(&state).checked);
    state.disabled.push("VPAREAS");
    state.checked.push("VPAREAS");
    assert!(!item(&state).enabled, "grayed out with nothing to show");
    assert!(item(&state).checked, "checked when on");
}

/// An app with one viewport area and VPAREAS on, the Model view fitted
/// round the area, and the window point on its bottom edge.
fn app_with_area_shown() -> (OpenCADStudio, iced::Point) {
    let mut app = fresh_app();
    add_area(&mut app, Vector3::UNIT_Z);
    app.set_viewport_areas(true);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow_mut()
        .fit_to_bounds_f64(
            glam::DVec3::new(-1000.0, -1000.0, 0.0),
            glam::DVec3::new(11000.0, 6000.0, 0.0),
            800.0 / 600.0,
        );
    let tile = app.tabs[i].scene.active_model_tile_bounds(800.0, 600.0);
    let bounds = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: tile.width,
        height: tile.height,
    };
    let edge = app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow()
        .project(glam::DVec3::new(5000.0, 0.0, 0.0), bounds)
        .unwrap();
    (app, iced::Point::new(tile.x + edge.x, tile.y + edge.y))
}

/// One click at `cursor`, with what its release sends run as the
/// runtime would run it.
fn click(app: &mut OpenCADStudio, cursor: iced::Point) {
    use crate::app::Message;
    use crate::ui::messages::ViewportMsg;
    use iced::futures::StreamExt;
    let _ = app.update(Message::Viewport(ViewportMsg::Move(cursor)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(cursor)));
    let task = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    if let Some(mut stream) = iced_runtime::task::into_stream(task) {
        while let Some(action) = iced::futures::executor::block_on(stream.next()) {
            if let iced_runtime::Action::Output(message) = action {
                let _ = app.update(message);
            }
        }
    }
}

/// Two clicks at `cursor`, as the user makes them.
fn double_click(app: &mut OpenCADStudio, cursor: iced::Point) {
    click(app, cursor);
    click(app, cursor);
}

fn layout(app: &OpenCADStudio) -> String {
    app.tabs[app.active_tab]
        .scene
        .session
        .current_layout
        .clone()
}

/// In each way a click on empty space starts a selection window (PICKDRAG
/// 2, the default, arms it on release; 0 on press; PICKAUTO off arms none),
/// the second click opens the layout and leaves no window open.
#[test]
fn double_click_on_a_viewport_area_opens_its_layout() {
    for (pick_drag, pick_auto) in [(2, None), (0, None), (2, Some(4))] {
        let (mut app, edge) = app_with_area_shown();
        app.pick_drag_mode = pick_drag;
        if let Some(value) = pick_auto {
            app.prefs.pick_auto = value;
        }
        double_click(&mut app, edge);
        let case = format!("PICKDRAG {pick_drag}, PICKAUTO {pick_auto:?}");
        assert_eq!(layout(&app), "A-101", "{case}");
        let sel = app.tabs[app.active_tab].scene.selection.borrow();
        assert!(
            sel.gesture.box_anchor.is_none(),
            "{case}: no selection window is left open"
        );
    }
}

#[test]
fn double_click_on_a_viewport_area_does_nothing_when_switched_off() {
    let (mut app, edge) = app_with_area_shown();
    app.set_viewport_areas(false);
    double_click(&mut app, edge);
    assert_eq!(layout(&app), "Model");
}

#[test]
fn double_click_on_text_over_a_viewport_area_edits_the_text() {
    let (mut app, edge) = app_with_area_shown();
    let i = app.active_tab;
    let text = document::entities::Text::with_value("A", Vector3::new(4900.0, -100.0, 0.0))
        .with_height(400.0);
    let text = app.tabs[i].scene.add_entity(EntityType::Text(Box::new(text)));
    double_click(&mut app, edge);
    assert!(
        app.text_inline
            .as_ref()
            .is_some_and(|editor| editor.editing == Some(text)),
        "the text editor opens on the text"
    );
    assert_eq!(
        layout(&app),
        "Model",
        "the text editor takes the double-click"
    );
}

#[test]
fn a_checked_viewport_areas_row_can_always_be_cleared() {
    let mut app = fresh_app();
    app.set_viewport_areas(true);
    let state = app.menu_state();
    assert!(state.checked.contains(&"VPAREAS"));
    assert!(
        !state.disabled.contains(&"VPAREAS"),
        "on, with nothing to show, the row still turns it off"
    );
}

#[test]
fn double_click_inside_a_viewport_area_does_nothing() {
    let (mut app, _) = app_with_area_shown();
    let i = app.active_tab;
    let (width, height) = app.tabs[i].scene.selection.borrow().view.vp_size;
    let bounds = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width,
        height,
    };
    let middle = app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow()
        .project(glam::DVec3::new(5000.0, 2500.0, 0.0), bounds)
        .unwrap();
    double_click(&mut app, iced::Point::new(middle.x, middle.y));
    assert_eq!(
        layout(&app),
        "Model",
        "only the outline and its label open the layout"
    );
}

#[test]
fn double_click_on_a_viewport_area_needs_pickfirst_and_no_command() {
    let (mut app, edge) = app_with_area_shown();
    app.prefs.pick_first = false;
    double_click(&mut app, edge);
    assert_eq!(layout(&app), "Model", "PICKFIRST off");

    let (mut app, edge) = app_with_area_shown();
    let _ = app.run_command_line("LINE");
    double_click(&mut app, edge);
    assert_eq!(layout(&app), "Model", "the clicks go to LINE");
}

#[test]
fn a_new_drawing_follows_the_viewport_areas_setting() {
    let mut app = fresh_app();
    app.set_viewport_areas(true);
    app.automation_op(r#"{"op":"new"}"#);
    assert!(
        app.tabs[app.active_tab]
            .scene
            .display_settings
            .viewport_areas
    );
}
