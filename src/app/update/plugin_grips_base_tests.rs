//! Plugin grips that move one end of a straight element (API v70): the
//! plugin's grip wins the press over an entity grip at the same place, and
//! the drag's drafting aids measure from the drafting base the plugin
//! declares, the element's other end.

use document::entities::Line;
use document::types::{Handle, Vector3};
use document::EntityType;
use ocs_plugin_api::host::{
    CustomGripPhase, CustomGripResponse, PluginGrip, PluginGripBased, PluginGripShape,
};

use crate::app::OpenCADStudio;
use crate::plugin::grip_points;

const PLUGIN: &str = "test.grip-base";

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, 800.0);
    app.snapper.snap_enabled = false;
    app.snapper.grid_snap_on = false;
    app
}

fn grip(point: [f64; 3]) -> PluginGrip {
    PluginGrip {
        grip_id: 1,
        anchor: None,
        point,
        axis: None,
        xy_plane: true,
        shape: PluginGripShape::Square,
    }
}

fn declare(app: &mut OpenCADStudio, point: [f64; 3], base: Option<[f64; 3]>) {
    let i = app.active_tab;
    let mut host = crate::app::plugin_host::HostSession::new(app, i);
    let based = vec![PluginGripBased {
        grip: grip(point),
        drafting_base: base,
    }];
    host.set_plugin_grips_based(PLUGIN, based)
        .expect("declaration accepted");
}

fn screen_of(app: &OpenCADStudio, world: [f64; 3]) -> iced::Point {
    let i = app.active_tab;
    let (vw, vh) = app.tabs[i].scene.selection.borrow().view.vp_size;
    let tile = app.tabs[i].scene.active_model_tile_bounds(vw, vh);
    let bounds = iced::Rectangle {
        width: tile.width,
        height: tile.height,
        ..iced::Rectangle::default()
    };
    let screen = app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow()
        .project(glam::DVec3::new(world[0], world[1], world[2]), bounds)
        .expect("world point is in view");
    iced::Point::new(screen.x + tile.x, screen.y + tile.y)
}

/// The phases and points a sink received, newest last.
type SeenEvents = std::rc::Rc<std::cell::RefCell<Vec<(CustomGripPhase, [f64; 3])>>>;

/// The points the sink received for `phase`, newest last.
fn sink() -> SeenEvents {
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = std::rc::Rc::clone(&events);
    grip_points::install_in_process_sink(PLUGIN, move |_host, event| {
        seen.borrow_mut().push((event.phase, event.point));
        CustomGripResponse::default()
    });
    events
}

fn press(app: &mut OpenCADStudio, point: iced::Point) {
    let i = app.active_tab;
    {
        let mut selection = app.tabs[i].scene.selection.borrow_mut();
        selection.input.last_move_pos = Some(point);
        selection.input.left_down = true;
        selection.input.left_press_pos = Some(point);
        selection.input.left_dragging = false;
    }
    let _ = app.on_viewport_left_press();
}

/// A selected line's endpoint, away from the coordinate-system icon at
/// the origin, carries its own grip; a plugin grip declared
/// on that endpoint takes the press, and the line's grip does not engage.
#[test]
fn a_plugin_grip_wins_over_an_entity_grip_at_the_same_place() {
    let mut app = app();
    let i = app.active_tab;
    let line = {
        let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
        host.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(5.0, 5.0, 0.0),
            Vector3::new(15.0, 5.0, 0.0),
        )))
    };
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(line, false);
    app.refresh_selected_grips();
    assert!(!app.tabs[i].selected_grips.is_empty());
    let events = sink();
    declare(&mut app, [5.0, 5.0, 0.0], None);

    let at = screen_of(&app, [5.0, 5.0, 0.0]);
    press(&mut app, at);

    assert!(
        app.tabs[i].active_grip.is_none(),
        "the line's grip stayed idle"
    );
    assert!(app.tabs[i].active_plugin_grip.is_some());
    assert_eq!(
        events.borrow().first().map(|e| e.0),
        Some(CustomGripPhase::Begin)
    );
    let _ = app.cancel_plugin_grip_drag();
    grip_points::remove_in_process_sink(PLUGIN);
    let _: Handle = line;
}

/// With ortho on, a grip at (10, 5) whose base is the origin moves along
/// the X axis through the origin for a cursor at (11, 1): the element from
/// the origin to the grip comes out straight. Without a base the drag stays
/// on the vertical through the grip's own point.
#[test]
fn ortho_measures_a_plugin_grip_drag_from_its_drafting_base() {
    for (base, expected) in [(Some([0.0, 0.0, 0.0]), [11.0, 0.0]), (None, [10.0, 1.0])] {
        let mut app = app();
        app.drafting_settings.ortho_mode = true;
        app.prefs.polar = false;
        let i = app.active_tab;
        let events = sink();
        declare(&mut app, [10.0, 5.0, 0.0], base);
        let start = screen_of(&app, [10.0, 5.0, 0.0]);
        let tile_start = {
            let (vw, vh) = app.tabs[i].scene.selection.borrow().view.vp_size;
            let tile = app.tabs[i].scene.active_model_tile_bounds(vw, vh);
            iced::Point::new(start.x - tile.x, start.y - tile.y)
        };
        let candidate = app
            .hit_plugin_grip(i, tile_start)
            .expect("grip is hittable");
        let _ = app.begin_plugin_grip_drag(i, &candidate);
        let to = screen_of(&app, [11.0, 1.0, 0.0]);
        let _ = app.on_viewport_move(to);
        let moved = events
            .borrow()
            .iter()
            .rev()
            .find(|e| e.0 == CustomGripPhase::Move)
            .map(|e| e.1)
            .expect("a move reached the plugin");
        assert!(
            (moved[0] - expected[0]).abs() < 1e-4 && (moved[1] - expected[1]).abs() < 1e-4,
            "base {base:?}: {moved:?}"
        );
        let _ = app.cancel_plugin_grip_drag();
        grip_points::remove_in_process_sink(PLUGIN);
    }
}
