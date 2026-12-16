//! The snap and grid spacing belongs to the drawing: each drawing, pane and
//! layout viewport has its own, and a save keeps it.

use super::*;
use crate::scene::ViewSpacing;
use crate::ui::messages::{SpaceMsg, TabMsg};
use crate::ui::window::drafting_settings::{DraftingMsg, DraftingSettingsTab};
use document::entities::Viewport;
use document::EntityType;

const OWN: ViewSpacing = ViewSpacing {
    snap: [0.1, 0.2],
    grid: [0.3, 0.6],
    major_every: 4,
};

fn new_drawing(app: &mut OpenCADStudio) -> usize {
    let _ = app.update(Message::Tab(TabMsg::New));
    app.active_tab
}

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

/// The spacing in use: the grid's, and the snap engine's beside it.
fn live(app: &OpenCADStudio) -> ViewSpacing {
    let spacing = app.drafting_settings.spacing;
    assert_eq!(
        [app.snapper.snap_spacing_x, app.snapper.snap_spacing_y],
        spacing.snap.map(|step| step as f32),
        "the snap engine uses the spacing"
    );
    spacing
}

fn open_dialog(app: &mut OpenCADStudio) {
    let _ = app.update(Message::Drafting(DraftingMsg::OpenDraftingSettings(
        DraftingSettingsTab::SnapAndGrid,
    )));
}

#[test]
fn a_new_drawing_has_the_metric_spacing_whatever_the_last_one_had() {
    let mut app = app();
    assert_eq!(live(&app), ViewSpacing::of_units(true));
    app.set_view_spacing(app.active_tab, OWN);
    new_drawing(&mut app);
    assert_eq!(live(&app), ViewSpacing::of_units(true));
}

#[test]
fn each_drawing_keeps_its_spacing_at_a_tab_switch() {
    let mut app = app();
    let first = app.active_tab;
    app.set_view_spacing(first, OWN);
    let second = new_drawing(&mut app);
    let other = ViewSpacing {
        snap: [5.0; 2],
        ..ViewSpacing::of_units(true)
    };
    app.set_view_spacing(second, other);
    let _ = app.update(Message::Tab(TabMsg::Switch(first)));
    assert_eq!(live(&app), OWN);
    let _ = app.update(Message::Tab(TabMsg::Switch(second)));
    assert_eq!(live(&app), other);
    // Closing a drawing goes back to the spacing and the grid of the one that
    // shows.
    assert!(!app.panels_shown.show_grid);
    let _ = app.update(Message::StatusBar(
        crate::ui::messages::StatusBarMsg::ToggleGrid,
    ));
    assert!(app.panels_shown.show_grid);
    let id = app.tabs[second].id;
    app.tabs[second].dirty = false;
    let _ = app.update(Message::Tab(TabMsg::Close(id)));
    assert_eq!(app.active_tab, first);
    assert_eq!(live(&app), OWN);
    assert!(
        !app.panels_shown.show_grid,
        "the first drawing's grid is off"
    );
}

#[test]
fn a_drawing_made_active_in_another_way_gets_its_spacing_too() {
    let mut app = app();
    let first = app.active_tab;
    app.set_view_spacing(first, OWN);
    new_drawing(&mut app);
    app.active_tab = first;
    let _ = app.dispatch_command("SETVAR GRIDUNIT 4,8");
    let expected = ViewSpacing {
        grid: [4.0, 8.0],
        ..OWN
    };
    assert_eq!(live(&app), expected, "GRIDUNIT changes only the grid");
    app.active_tab = first + 1;
    let _ = app.update(Message::Noop);
    assert_eq!(live(&app), ViewSpacing::of_units(true));
}

/// The drawing of the active tab as a save writes it.
fn saved_bytes(app: &mut OpenCADStudio, ext: &str) -> Vec<u8> {
    let i = app.active_tab;
    app.sync_view_state_for_save(i);
    let doc = app.tabs[i].document_for_save();
    crate::io::save_to_bytes(&doc, ext, doc.version).unwrap()
}

/// The drawing of the active tab, saved as `ext` and opened in a new tab.
fn save_and_open(app: &mut OpenCADStudio, ext: &str) {
    let bytes = saved_bytes(app, ext);
    let opened = crate::io::load_bytes(&format!("drawing.{ext}"), bytes).unwrap();
    let i = new_drawing(app);
    assert_eq!(live(app), ViewSpacing::of_units(true));
    app.tabs[i].scene.session.document = opened;
    app.tabs[i].scene.restore_saved_camera();
    app.adopt_view_display(i);
}

#[test]
fn a_saved_drawing_opens_with_its_spacing() {
    for ext in ["dwg", "dxf"] {
        let mut app = app();
        app.set_view_spacing(app.active_tab, OWN);
        save_and_open(&mut app, ext);
        assert_eq!(live(&app), OWN, "{ext}");
    }
}

#[test]
fn a_saved_drawing_keeps_the_spacing_of_each_pane() {
    for ext in ["dwg", "dxf"] {
        let mut app = app();
        let i = app.active_tab;
        app.tabs[i].scene.split_active_pane(false);
        app.focus_model_pane(1);
        app.set_view_spacing(i, OWN);
        save_and_open(&mut app, ext);
        assert_eq!(live(&app), OWN, "{ext}: the active pane is first");
        app.focus_model_pane(1);
        assert_eq!(live(&app), ViewSpacing::of_units(true), "{ext}");
    }
}

#[test]
fn a_new_drawing_takes_the_spacing_of_its_template() {
    let template = std::env::temp_dir().join(format!("ocs_spacing_{}.dwt", std::process::id()));
    let mut app = app();
    app.set_view_spacing(app.active_tab, OWN);
    std::fs::write(&template, saved_bytes(&mut app, "dwg")).unwrap();
    new_drawing(&mut app);
    let applied = app.apply_template(&template.to_string_lossy());
    let _ = std::fs::remove_file(&template);
    assert!(applied.is_ok(), "{applied:?}");
    assert_eq!(live(&app), OWN);
}

#[test]
fn only_a_changed_spacing_marks_the_drawing_as_changed() {
    let mut app = app();
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    open_dialog(&mut app);
    let _ = app.update(Message::Drafting(DraftingMsg::SettingsOk));
    assert!(!app.tabs[i].dirty, "OK with no change");
    open_dialog(&mut app);
    let _ = app.update(Message::Drafting(DraftingMsg::SettingsGridXChanged(
        "2.5".into(),
    )));
    let _ = app.update(Message::Drafting(DraftingMsg::SettingsOk));
    assert!(app.tabs[i].dirty, "the dialog");
    assert_eq!(live(&app).grid, [2.5, 10.0]);
    app.tabs[i].dirty = false;
    let _ = app.dispatch_command("SETVAR GRIDUNIT 4,8");
    assert!(app.tabs[i].dirty, "GRIDUNIT");
    assert_eq!(app.tabs[i].scene.active_view_spacing().grid, [4.0, 8.0]);
}

#[test]
fn the_open_dialog_follows_the_drawing_that_becomes_active() {
    let mut app = app();
    let first = app.active_tab;
    app.set_view_spacing(first, OWN);
    let second = new_drawing(&mut app);
    let header = &mut app.tabs[second].scene.session.document.header;
    header.linear_unit_format = 4;
    header.linear_unit_precision = 4;
    let feet = ViewSpacing {
        snap: [18.0; 2],
        grid: [6.0; 2],
        major_every: 12,
    };
    app.set_view_spacing(second, feet);
    let _ = app.update(Message::Tab(TabMsg::Switch(first)));
    open_dialog(&mut app);
    let _ = app.update(Message::Tab(TabMsg::Switch(second)));
    let state = app
        .drafting_settings
        .drafting_settings_state
        .as_ref()
        .expect("the dialog stays open");
    assert_eq!(
        (state.snap_x_input.as_str(), state.grid_major_input.as_str()),
        ("1'-6\"", "12")
    );
    assert!(state.snap_equal);
    assert!(
        !app.drafting_settings_dirty(),
        "a switch changes no setting"
    );
    let _ = app.update(Message::Drafting(DraftingMsg::SettingsOk));
    assert_eq!(app.tabs[second].scene.active_view_spacing(), feet);
    assert_eq!(app.tabs[first].scene.active_view_spacing(), OWN);
}

#[test]
fn each_pane_draws_and_snaps_with_its_own_spacing() {
    let mut app = app();
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.split_active_pane(false);
    for tile in scene.view_state.model_tiles.borrow_mut().iter_mut() {
        tile.grid_on = true;
    }
    app.focus_model_pane(0);
    app.set_view_spacing(i, OWN);
    app.focus_model_pane(1);
    assert_eq!(live(&app), ViewSpacing::of_units(true));
    let drawn: Vec<_> = app.tabs[i]
        .scene
        .grid_views(800.0, 600.0)
        .into_iter()
        .map(|(_, _, _, spacing)| spacing)
        .collect();
    assert_eq!(drawn, [OWN, ViewSpacing::of_units(true)]);
    app.focus_model_pane(0);
    assert_eq!(live(&app), OWN);
}

#[test]
fn a_viewport_arrangement_keeps_the_spacing_in_each_pane() {
    use iced::widget::pane_grid::{Axis, Configuration};
    let mut app = app();
    let i = app.active_tab;
    app.set_view_spacing(i, OWN);
    app.tabs[i].scene.set_model_panes(Configuration::Split {
        axis: Axis::Vertical,
        ratio: 0.5,
        a: Box::new(Configuration::Pane(0)),
        b: Box::new(Configuration::Pane(1)),
    });
    let tiles = app.tabs[i].scene.view_state.model_tiles.borrow();
    let spacings: Vec<_> = tiles.iter().map(|tile| tile.spacing).collect();
    assert_eq!(spacings, [OWN, OWN]);
}

/// A file with no usable spacing: the default follows MEASUREMENT.
#[test]
fn a_drawing_without_a_spacing_gets_the_default_of_its_units() {
    for (measurement, metric) in [(0, false), (1, true)] {
        let mut app = app();
        let i = app.active_tab;
        app.sync_view_state_for_save(i);
        let document = &mut app.tabs[i].scene.session.document;
        document.header.measurement = measurement;
        for vport in document.vports.iter_mut() {
            vport.snap_spacing = document::types::Vector2::new(0.0, 0.0);
            vport.grid_spacing = document::types::Vector2::new(0.0, 0.0);
        }
        app.tabs[i].scene.restore_saved_camera();
        app.adopt_view_display(i);
        assert_eq!(live(&app), ViewSpacing::of_units(metric));
    }
}

#[test]
fn a_layout_viewport_has_its_own_spacing() {
    let mut app = app();
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.session.document.add_layout("Sheet").unwrap();
    scene.set_current_layout("Sheet".into());
    let mut viewport = Viewport::new();
    viewport.id = 2;
    viewport.width = 100.0;
    viewport.height = 100.0;
    viewport.grid_spacing = document::types::Vector3::new(2.0, 3.0, 0.0);
    viewport.status.grid_on = true;
    viewport.turn_on();
    let handle = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let drawn = scene.grid_views(800.0, 600.0);
    let (_, _, _, spacing) = drawn
        .iter()
        .find(|(_, _, view, _)| *view == handle)
        .expect("the viewport draws its grid");
    assert_eq!(spacing.grid, [2.0, 3.0]);
    let _ = app.update(Message::Space(SpaceMsg::EnterViewport(handle)));
    assert_eq!(live(&app).grid, [2.0, 3.0]);
    app.set_view_spacing(i, OWN);
    let _ = app.update(Message::Space(SpaceMsg::ExitViewport));
    assert_ne!(live(&app), OWN, "the sheet has its own");
    let Some(EntityType::Viewport(viewport)) =
        app.tabs[i].scene.session.document.get_entity(handle)
    else {
        panic!("the viewport");
    };
    assert_eq!(
        (viewport.snap_spacing.x, viewport.snap_spacing.y),
        (0.1, 0.2)
    );
    assert_eq!(
        (viewport.grid_spacing.x, viewport.grid_spacing.y),
        (0.3, 0.6)
    );
    assert_eq!(viewport.grid_major, 4);
    let _ = app.update(Message::Space(SpaceMsg::EnterViewport(handle)));
    assert_eq!(live(&app), OWN);
}
