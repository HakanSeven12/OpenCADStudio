use super::*;

// ── API v53: double-clicks on entities a plugin owns ────────────────────

// What the tests' stand-in owner of an XDATA app answers, and the
// double-clicks it was offered.
thread_local! {
    pub(in crate::app::plugin_host) static TEST_DOUBLE_CLICK_OWNER:
        std::cell::RefCell<Option<(String, bool)>> = const { std::cell::RefCell::new(None) };
    pub(in crate::app::plugin_host) static TEST_DOUBLE_CLICKS: std::cell::RefCell<Vec<Handle>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// A solid hatch over (0,0)–(10,10) carrying XDATA of `app_name`, and the
/// viewport-local point at its centre.
pub(super) fn app_with_owned_hatch(app_name: &str) -> (OpenCADStudio, Handle, iced::Point) {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
    use document::types::Vector2;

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
    hatch
        .common
        .extended_data
        .add_record(document::xdata::ExtendedDataRecord::new(app_name));
    let handle = app.tabs[i]
        .scene
        .add_entity(EntityType::Hatch(Box::new(hatch)));
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow_mut()
        .fit_to_bounds_f64(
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
        .project(glam::DVec3::new(5.0, 5.0, 0.0), bounds)
        .unwrap();
    (app, handle, iced::Point::new(inside.x, inside.y))
}

/// A double-click at `cursor`, through the model-space double-click
/// handler. Driving it by clicks would time the pair with the wall clock,
/// which a slow first update in a test build can push past the window.
fn double_click(app: &mut OpenCADStudio, cursor: iced::Point) {
    let i = app.active_tab;
    let (width, height) = app.tabs[i].scene.selection.borrow().view.vp_size;
    let bounds = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width,
        height,
    };
    let _ = app.double_click_edit(i, cursor, &None, bounds);
}

/// A double-click on an entity carrying a plugin's XDATA app goes to that
/// plugin first. When the plugin handles it the host opens nothing of its
/// own; when it declines, the host's editor opens as before (HATCHEDIT for
/// a hatch). An entity of another app is not offered to the plugin.
#[test]
fn a_plugin_takes_the_double_click_on_its_entity_or_leaves_it_to_the_host() {
    for (app_name, handled, offered, command) in [
        ("OWNERAPP", true, true, None),
        ("OWNERAPP", false, true, Some("HATCHEDIT")),
        ("OTHERAPP", true, false, Some("HATCHEDIT")),
    ] {
        let (mut app, handle, cursor) = app_with_owned_hatch(app_name);
        TEST_DOUBLE_CLICK_OWNER.with(|owner| {
            *owner.borrow_mut() = Some(("OWNERAPP".to_owned(), handled));
        });
        TEST_DOUBLE_CLICKS.with(|clicks| clicks.borrow_mut().clear());

        double_click(&mut app, cursor);

        let clicks = TEST_DOUBLE_CLICKS.with(|clicks| clicks.borrow().clone());
        TEST_DOUBLE_CLICK_OWNER.with(|owner| *owner.borrow_mut() = None);
        let i = app.active_tab;
        let active = app.tabs[i].active_cmd.as_ref().map(|cmd| cmd.name());
        assert_eq!(clicks == [handle], offered, "{app_name}, handled {handled}");
        assert_eq!(active, command, "{app_name}, handled {handled}");
    }
}
