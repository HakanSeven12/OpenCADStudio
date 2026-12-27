//! Point clouds hidden in one view: what a view draws, picks and zooms to
//! without them, and that the choice stays with its view and out of the
//! drawing. Two made-up clouds of 30 m by 30 m, 100 m apart.

use super::las_attach_tests::{attach, flight, history, run, E, N};
use super::test_support::new_app;
use super::*;
use crate::command::StepInput;
use crate::scene::hidden_clouds::HiddenClouds;
use crate::ui::window::pc_manager::{self, PcManagerMsg};
use iced::{Point, Rectangle, Size};

const VIEW: Size = Size::new(800.0, 600.0);

/// A drawing with the clouds "west" and "far east", framed.
fn two_clouds(test: &str) -> (OpenCADStudio, [Handle; 2]) {
    let mut app = new_app();
    let folder = std::env::temp_dir().join(format!("ocs-hide-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, away) in [("west", 0.0), ("far east", 100.0)] {
        let mut file = flight();
        file.offset[0] += away;
        let path = folder.join(format!("{name}.las"));
        std::fs::rename(file.write(&format!("hide-{test}-{away}.las")), &path).unwrap();
        attach(&mut app, "-POINTCLOUDATTACH", &path);
    }
    app.tabs[app.active_tab].scene.selection.borrow_mut().view.vp_size = (VIEW.width, VIEW.height);
    run(&mut app, "ZOOM E");
    let clouds = pc_manager::clouds(&app.tabs[app.active_tab].scene.session.document, &[]);
    let of = |name: &str| clouds.iter().find(|cloud| cloud.name == name).expect(name).handle;
    let handles = [of("west"), of("far east")];
    (app, handles)
}

fn scene(app: &OpenCADStudio) -> &crate::scene::Scene {
    &app.tabs[app.active_tab].scene
}

fn hidden(app: &OpenCADStudio, tile: usize) -> Vec<Handle> {
    scene(app).hidden_clouds_of(tile).iter().copied().collect()
}

/// The clouds whose points the view `tile` draws.
fn drawn_in(app: &OpenCADStudio, tile: usize) -> Vec<Handle> {
    let scene = scene(app);
    let block = scene.model_space_block_handle();
    let set = scene.point_clouds_for_viewport(
        block,
        &Default::default(),
        false,
        tile as u64,
        &scene.hidden_clouds_of(tile),
        &scene.cloud_look_of(tile),
        None,
    );
    set.entities.iter().copied().collect()
}

fn selected(app: &OpenCADStudio) -> Vec<Handle> {
    scene(app).selected_handles_in_order()
}

/// A click in the current view on the west side of the box of a cloud.
fn click(app: &mut OpenCADStudio, east: f64) {
    let tile = scene(app).active_model_tile_bounds(VIEW.width, VIEW.height);
    let bounds = Rectangle::with_size(tile.size());
    let at = glam::DVec3::new(east, N + 10.0, 50.0);
    let at = scene(app).view_state.camera.borrow().project(at, bounds).expect("in view");
    let _ = app.on_viewport_move(Point::new(tile.x + at.x, tile.y + at.y));
    let _ = app.on_viewport_left_press();
    let _ = app.on_viewport_left_release();
}

/// The width and the middle of the current view, in metres.
fn framed(app: &OpenCADStudio) -> (f64, f64) {
    let camera = scene(app).view_state.camera.borrow();
    (f64::from(camera.ortho_size()) * 2.0, camera.target.x)
}

fn feed(app: &mut OpenCADStudio, step: StepInput) {
    let task = app.feed_command(step);
    app.drive_headless_task(task).expect("the step");
}

fn manager(app: &mut OpenCADStudio, message: PcManagerMsg) {
    let _ = app.update(Message::PcManager(message));
}

#[test]
fn each_view_draws_its_own_clouds() {
    let (mut app, [west, east]) = two_clouds("draws");
    let i = app.active_tab;
    app.tabs[i].scene.split_active_pane(false);
    app.focus_model_pane(1);
    run(&mut app, "POINTCLOUDHIDE HIDE west");
    assert_eq!(drawn_in(&app, 0), [west, east]);
    assert_eq!(drawn_in(&app, 1), [east]);
    app.focus_model_pane(0);
    run(&mut app, "POINTCLOUDHIDE ONLY west");
    assert_eq!(drawn_in(&app, 0), [west]);
    assert_eq!(drawn_in(&app, 1), [east]);
    run(&mut app, "POINTCLOUDHIDE SHOW far east");
    assert_eq!(drawn_in(&app, 0), [west, east]);
    // The section of Quick Profile belongs to no view: it takes them all.
    run(&mut app, "POINTCLOUDHIDE ONLY west");
    assert_eq!(scene(&app).point_cloud_views().len(), 2);
}

#[test]
fn clicks_boxes_and_select_all_leave_out_what_the_view_hides() {
    let (mut app, [west, east]) = two_clouds("picks");
    let i = app.active_tab;
    click(&mut app, E);
    assert_eq!(selected(&app), [west], "the click finds the cloud");
    run(&mut app, "POINTCLOUDHIDE HIDE west");
    assert!(selected(&app).is_empty(), "a cloud just hidden is not selected");
    click(&mut app, E);
    assert!(selected(&app).is_empty());
    let all = [E - 5.0, N - 5.0, E + 200.0, N + 50.0];
    let boxed = |app: &OpenCADStudio| {
        let mut found: Vec<Handle> = scene(app).interaction_handles_in_world_aabb(all).into_iter().collect();
        found.sort();
        found
    };
    assert_eq!(boxed(&app), [east]);
    app.tabs[i].scene.select_all_visible();
    assert_eq!(selected(&app), [east]);
    app.tabs[i].scene.invert_selection();
    assert!(selected(&app).is_empty());
    run(&mut app, "POINTCLOUDHIDE ALL");
    assert_eq!(boxed(&app), [west, east]);
    click(&mut app, E);
    assert_eq!(selected(&app), [west]);
}

/// The snap under the pointer on the side of the box of a cloud.
fn snap(app: &mut OpenCADStudio) -> Option<glam::DVec3> {
    app.snapper.snap_enabled = true;
    app.snapper.enabled = [crate::snap::SnapType::Nearest].into_iter().collect();
    let task = app.dispatch_command("LINE");
    app.drive_headless_task(task).unwrap();
    let bounds = Rectangle::with_size(VIEW);
    let at = scene(app).view_state.camera.borrow().project(glam::DVec3::new(E, N + 10.0, 50.0), bounds).expect("in view");
    let _ = app.on_viewport_move(Point::new(at.x, at.y));
    let found = app.tabs[app.active_tab].snap_result.map(|hit| hit.world);
    feed(app, StepInput::Escape);
    found.filter(|world| (world.x - E).abs() < 0.01)
}

#[test]
fn object_snaps_leave_out_what_the_view_hides() {
    let (mut app, _) = two_clouds("snaps");
    assert!(snap(&mut app).is_some(), "the side of the box is a snap");
    run(&mut app, "POINTCLOUDHIDE HIDE west");
    assert!(snap(&mut app).is_none());
    run(&mut app, "POINTCLOUDHIDE ALL");
    assert!(snap(&mut app).is_some());
}

/// Other objects are picked as before while a view hides a cloud.
#[test]
fn a_hidden_cloud_takes_nothing_else_with_it() {
    let (mut app, _) = two_clouds("others");
    run(&mut app, "LINE 500050,6900000 500050,6900030 ");
    let line = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .find(|entity| matches!(entity, document::EntityType::Line(_)))
        .expect("the line")
        .common()
        .handle;
    run(&mut app, "POINTCLOUDHIDE HIDE west");
    click(&mut app, E + 50.0);
    assert_eq!(selected(&app), [line]);
}

#[test]
fn a_cloud_selected_in_one_view_has_no_grips_where_it_is_hidden() {
    let (mut app, [west, _]) = two_clouds("grips");
    let i = app.active_tab;
    app.tabs[i].scene.split_active_pane(false);
    app.focus_model_pane(1);
    run(&mut app, "POINTCLOUDHIDE HIDE west");
    app.focus_model_pane(0);
    app.tabs[i].scene.replace_selection_exact(&[west]);
    app.refresh_selected_grips();
    assert!(!app.tabs[i].selected_grips.is_empty());
    app.focus_model_pane(1);
    assert!(app.tabs[i].selected_grips.is_empty());
    assert_eq!(selected(&app), [west], "crossing a view keeps the selection");
    app.focus_model_pane(0);
    assert!(!app.tabs[i].selected_grips.is_empty());
}

#[test]
fn zoom_extents_frames_what_the_view_shows() {
    let (mut app, _) = two_clouds("zoom");
    let (both, _) = framed(&app);
    run(&mut app, "POINTCLOUDHIDE ONLY west");
    run(&mut app, "ZOOM E");
    let (one, middle) = framed(&app);
    assert!(one < both * 0.6, "{one} of {both}");
    assert!((middle - (E + 15.0)).abs() < 1.0, "{middle}");
    // The other view keeps extents of its own when every view is fitted.
    let i = app.active_tab;
    app.tabs[i].scene.split_active_pane(false);
    app.focus_model_pane(1);
    run(&mut app, "POINTCLOUDHIDE ONLY far east");
    app.tabs[i].scene.fit_all_model_viewports();
    let (_, middle) = framed(&app);
    assert!((middle - (E + 115.0)).abs() < 1.0, "{middle}");
    app.focus_model_pane(0);
    let (_, middle) = framed(&app);
    assert!((middle - (E + 15.0)).abs() < 1.0, "{middle}");
}

#[test]
fn a_new_view_starts_as_the_one_it_is_split_from_and_closing_keeps_the_rest() {
    let (mut app, [west, east]) = two_clouds("panes");
    let i = app.active_tab;
    run(&mut app, "POINTCLOUDHIDE HIDE west");
    app.tabs[i].scene.split_active_pane(false);
    assert_eq!([hidden(&app, 0), hidden(&app, 1)], [[west], [west]]);
    app.focus_model_pane(1);
    run(&mut app, "POINTCLOUDHIDE ONLY west");
    assert_eq!([hidden(&app, 0), hidden(&app, 1)], [[west], [east]]);
    app.tabs[i].scene.close_active_pane();
    assert_eq!(scene(&app).view_state.model_tiles.borrow().len(), 1);
    assert_eq!(hidden(&app, 0), [west]);
}

#[test]
fn hiding_is_no_undo_step_and_undo_keeps_it() {
    let (mut app, [west, east]) = two_clouds("undo");
    let i = app.active_tab;
    app.tabs[i].scene.split_active_pane(false);
    app.focus_model_pane(1);
    app.tabs[i].dirty = false;
    run(&mut app, "POINTCLOUDHIDE HIDE west");
    assert!(!app.tabs[i].dirty, "the drawing has not changed");
    // Erased and brought back, the cloud is hidden where it was.
    app.tabs[i].scene.replace_selection_exact(&[west]);
    run(&mut app, "ERASE");
    assert_eq!(drawn_in(&app, 0), [east]);
    run(&mut app, "U");
    assert_eq!(drawn_in(&app, 0), [west, east]);
    assert_eq!(drawn_in(&app, 1), [east]);
}

#[test]
fn a_layout_hides_nothing_and_coming_back_keeps_the_choice() {
    let (mut app, [west, _]) = two_clouds("layout");
    run(&mut app, "POINTCLOUDHIDE HIDE west");
    let i = app.active_tab;
    let layout = scene(&app).layout_names().into_iter().find(|name| name != "Model").expect("a layout");
    let _ = app.update(Message::Layout(crate::ui::messages::LayoutMsg::Switch(layout)));
    assert!(scene(&app).hidden_clouds().is_empty());
    assert!(app.pc_manager_views(i).is_none());
    run(&mut app, "POINTCLOUDHIDE ALL");
    assert!(history(&app).contains("works in the views of the Model tab"), "{}", history(&app));
    let _ = app.update(Message::Layout(crate::ui::messages::LayoutMsg::Switch("Model".into())));
    assert_eq!(hidden(&app, 0), [west]);
}

#[test]
fn another_drawing_and_an_opened_one_show_every_cloud() {
    let (mut app, [west, _]) = two_clouds("tabs");
    run(&mut app, "POINTCLOUDHIDE HIDE west");
    let first = app.active_tab;
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::New));
    assert_ne!(app.active_tab, first);
    assert!(hidden(&app, 0).is_empty());
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::Switch(first)));
    assert_eq!(hidden(&app, 0), [west]);
    app.tabs[first].note_document_loaded(None);
    assert!(hidden(&app, 0).is_empty());
}

/// Hidden, the points go from the memory of the view with them.
#[test]
fn a_view_keeps_one_set_of_points() {
    let (mut app, [west, east]) = two_clouds("cache");
    let weak = |app: &OpenCADStudio, concealed: &HiddenClouds| {
        let scene = scene(app);
        let block = scene.model_space_block_handle();
        std::sync::Arc::downgrade(&scene.point_clouds_for_viewport(block, &Default::default(), false, 0, concealed, &Default::default(), None))
    };
    let all = weak(&app, &HiddenClouds::default());
    assert!(all.upgrade().is_some());
    run(&mut app, "POINTCLOUDHIDE HIDE west");
    let one = weak(&app, &scene(&app).hidden_clouds());
    assert!(all.upgrade().is_none());
    assert!(one.upgrade().is_some());
    run(&mut app, "POINTCLOUDHIDE ONLY west");
    assert_eq!([hidden(&app, 0), drawn_in(&app, 0)], [[east], [west]]);
    assert!(one.upgrade().is_none());
}

#[test]
fn the_command_asks_takes_a_pick_or_a_name_and_says_what_is_wrong() {
    let (mut app, [west, east]) = two_clouds("asks");
    run(&mut app, "POINTCLOUDHIDE");
    feed(&mut app, StepInput::Enter);
    click(&mut app, E);
    assert_eq!(hidden(&app, 0), [west], "{}", history(&app));
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    assert!(history(&app).ends_with("Hidden in this view: west."), "{}", history(&app));
    // A hidden cloud has to be named; its name may have a space, or be the
    // handle.
    run(&mut app, "POINTCLOUDHIDE");
    feed(&mut app, StepInput::Text("Only".into()));
    feed(&mut app, StepInput::Text("nobody".into()));
    assert!(history(&app).contains("No point cloud has the name \"nobody\"."), "{}", history(&app));
    feed(&mut app, StepInput::Text("Far East".into()));
    assert_eq!(hidden(&app, 0), [west]);
    run(&mut app, "POINTCLOUDHIDE");
    feed(&mut app, StepInput::Text("S".into()));
    feed(&mut app, StepInput::Text(format!("{:X}", west.value())));
    assert!(hidden(&app, 0).is_empty());
    assert!(history(&app).ends_with("The view shows every point cloud."), "{}", history(&app));
    // What is selected is not asked for.
    let i = app.active_tab;
    app.tabs[i].scene.replace_selection_exact(&[east]);
    run(&mut app, "POINTCLOUDHIDE ONLY");
    assert_eq!(hidden(&app, 0), [west]);
    // Written with the prefix of a script it is the same command.
    run(&mut app, "_POINTCLOUDHIDE ONLY west");
    assert_eq!(hidden(&app, 0), [east]);
    run(&mut app, "POINTCLOUDHIDE SIDEWAYS");
    assert!(history(&app).contains("Invalid option keyword."));
}

#[test]
fn the_eyes_work_on_the_view_last_clicked() {
    let (mut app, [west, east]) = two_clouds("eyes");
    let i = app.active_tab;
    app.tabs[i].scene.split_active_pane(false);
    manager(&mut app, PcManagerMsg::View(1));
    // The pointer crosses the other view on its way to the manager.
    app.focus_model_pane(0);
    manager(&mut app, PcManagerMsg::Eye(west));
    assert_eq!([hidden(&app, 0), hidden(&app, 1)], [vec![], vec![west]]);
    manager(&mut app, PcManagerMsg::Eye(west));
    assert!(hidden(&app, 1).is_empty());
    // The row of a scan stands for its cloud, and a group for its clouds.
    manager(&mut app, PcManagerMsg::Select(format!("{:X}/scans", east.value())));
    manager(&mut app, PcManagerMsg::OnlySelected);
    assert_eq!(hidden(&app, 1), [west]);
    manager(&mut app, PcManagerMsg::Select("fixed".into()));
    manager(&mut app, PcManagerMsg::OnlySelected);
    assert!(hidden(&app, 1).is_empty());
    manager(&mut app, PcManagerMsg::Select("floating".into()));
    manager(&mut app, PcManagerMsg::OnlySelected);
    assert!(hidden(&app, 1).is_empty(), "an empty group hides nothing");
    // With another number of views the choice is the current view again.
    manager(&mut app, PcManagerMsg::Eye(east));
    app.focus_model_pane(1);
    app.tabs[i].scene.close_active_pane();
    assert_eq!(app.pc_manager_views(i).expect("the view").chosen, 0);
    manager(&mut app, PcManagerMsg::Eye(west));
    manager(&mut app, PcManagerMsg::ShowAll);
    assert!(hidden(&app, 0).is_empty());
}

/// Surface from Point Cloud over an area takes the clouds the view shows.
#[test]
fn an_area_takes_only_the_clouds_that_show() {
    let (mut app, _) = two_clouds("area");
    let area = format!("Window {} {N} {} {N} {} {} {} {}", E, E + 200.0, E + 200.0, N + 30.0, E, N + 30.0);
    let points = |app: &mut OpenCADStudio| {
        app.cloud_area_picked(&area);
        let window = app.dialogs.surface_dialogs.create.take().expect("the window");
        app.active_modal = None;
        window.cloud.rows[0].points.len()
    };
    let both = points(&mut app);
    run(&mut app, "POINTCLOUDHIDE HIDE west");
    assert_eq!(points(&mut app) * 2, both);
}

/// A view fitted without a cloud has the depth for it once it shows again,
/// whether or not it is the current view.
#[test]
fn a_cloud_shown_again_is_not_cut_off() {
    let (mut app, _) = two_clouds("depth");
    let i = app.active_tab;
    app.tabs[i].scene.split_active_pane(false);
    for (view, current) in [(0, 0), (1, 1), (1, 0)] {
        app.focus_model_pane(view);
        run(&mut app, "POINTCLOUDHIDE ONLY west");
        run(&mut app, "ZOOM E");
        app.focus_model_pane(current);
        manager(&mut app, PcManagerMsg::View(view));
        manager(&mut app, PcManagerMsg::ShowAll);
        app.focus_model_pane(view);
        let (min, max) = scene(&app).view_state.camera.borrow().fitted_model_bounds().expect("fitted");
        assert!(min.x < E + 1.0 && max.x > E + 129.0, "view {view} from {current}: {min} {max}");
    }
}
