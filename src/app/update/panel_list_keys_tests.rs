//! Up and Down in the lists of the Sheet Set Manager, the Point Cloud
//! Manager, Geometry Cleanup, the Traverse Editor and the Design Center after
//! a click in them.

use crate::app::{ArrowKey, Message, OpenCADStudio};
use crate::modules::civil::traverse::{Cell, Row, Side};
use crate::ui::dock::{Chrome, PanelId};
use crate::ui::list_keys::ListView;
use crate::ui::messages::{TabMsg, ViewportMsg};
use crate::ui::traverse_editor::{self, cell_id, TraverseMsg, ZoomMode};
use crate::ui::window::design_center::{self, DesignCenterMsg};
use crate::ui::window::files_palette::FilesMsg;
use crate::ui::window::geometry_cleanup::{self, ErrorType, GeometryCleanupMsg};
use crate::ui::window::layer_walk::LayerWalkMsg;
use crate::ui::window::layers::LayerMsg;
use crate::ui::window::pc_manager::{self, PcManagerMsg};
use crate::ui::window::sheet_set::{self, SheetSetMsg, SsDialog, SsmTab};
use crate::ui::window::xref_manager::{XrefMsg, XrefRowId};
use document::entities::{ExtendedEntity, ExtendedEntityData, Line, PointCloudExData};
use document::sheet_set::SheetSetDatabase;
use document::types::Vector3;
use document::{EntityType, Handle};
use iced::widget::text_input;

type Field = text_input::State<<iced::Renderer as iced::advanced::text::Renderer>::Paragraph>;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app
}

fn arrow(direction: ArrowKey) -> Message {
    Message::ArrowKeyPressed {
        direction,
        shortcut: String::new(),
        extend_selection: false,
    }
}

/// Sends `message` and what its tasks give back. `field` is a text field of
/// the window, for the questions the app asks its widgets.
fn send_with(
    app: &mut OpenCADStudio,
    message: Message,
    field: &mut Option<(iced::widget::Id, Field)>,
) {
    use iced::futures::StreamExt;
    let task = app.update(message);
    run(app, task, field);

    fn run(
        app: &mut OpenCADStudio,
        task: iced::Task<Message>,
        field: &mut Option<(iced::widget::Id, Field)>,
    ) {
        let Some(mut stream) = iced_runtime::task::into_stream(task) else {
            return;
        };
        while let Some(action) = iced::futures::executor::block_on(stream.next()) {
            match action {
                iced_runtime::Action::Output(message) => {
                    let next = app.update(message);
                    run(app, next, field);
                }
                iced_runtime::Action::Widget(mut operation) => {
                    if let Some((id, state)) = field {
                        operation.focusable(Some(id), iced::Rectangle::default(), state);
                    }
                    let _ = operation.finish();
                }
                _ => {}
            }
        }
    }
}

fn send(app: &mut OpenCADStudio, message: Message) {
    send_with(app, message, &mut None);
}

fn press(app: &mut OpenCADStudio, direction: ArrowKey, times: usize) {
    for _ in 0..times {
        send(app, arrow(direction));
    }
}

/// A list 100 high at its top, its content `content` high.
fn at_top(content: f32) -> ListView {
    ListView {
        offset: 0.0,
        height: 100.0,
        content,
    }
}

/// The messages of a click on the text `label` in `view`.
fn clicked(view: iced::Element<'_, Message>, label: &str) -> Vec<Message> {
    let mut ui = iced_test::simulator::Simulator::with_size(
        iced::Settings::default(),
        (1400.0, 600.0),
        view,
    );
    ui.click(label).expect(label);
    ui.into_messages().collect()
}

// ── Sheet Set Manager ───────────────────────────────────────────────────────

/// A set with the subset `Walls` (sheets `01`, `02`) and the sheet `03`, not
/// saved, in the open palette; the ids in the order shown.
fn sheet_app() -> (OpenCADStudio, [String; 5]) {
    let mut app = new_app();
    let ids = open_sheets(&mut app);
    (app, ids)
}

fn open_sheets(app: &mut OpenCADStudio) -> [String; 5] {
    let mut db = SheetSetDatabase::new("House", "");
    let set = db.sheet_set().id().to_string();
    let walls = db.add_subset(&set, "Walls", "").unwrap();
    let one = db.add_sheet(&walls, "01", "Plan", "").unwrap();
    let two = db.add_sheet(&walls, "02", "Plan", "").unwrap();
    let three = db.add_sheet(&set, "03", "Plan", "").unwrap();
    app.sheet_sets.sheet_set.sets.push(db);
    app.sheet_sets.sheet_set.current = Some(0);
    app.show_sheet_set_manager(true);
    [set, walls, one, two, three]
}

fn sheet_msg(app: &mut OpenCADStudio, message: SheetSetMsg) {
    send(app, Message::SheetSet(message));
}

fn sheet(app: &OpenCADStudio) -> Option<&str> {
    app.sheet_sets.sheet_set.selected.as_deref()
}

#[test]
fn the_sheet_tree_steps_through_the_rows_shown_and_stops_at_the_ends() {
    let (mut app, [set, walls, one, two, three]) = sheet_app();
    let tabs = app.tabs.len();
    sheet_msg(&mut app, SheetSetMsg::Select(one));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(sheet(&app), Some(two.as_str()));
    press(&mut app, ArrowKey::Down, 3);
    assert_eq!(
        sheet(&app),
        Some(three.as_str()),
        "the last row: Down stops"
    );
    // The subset folded: its sheets are passed over.
    sheet_msg(&mut app, SheetSetMsg::Expand(walls.clone()));
    press(&mut app, ArrowKey::Up, 1);
    assert_eq!(sheet(&app), Some(walls.as_str()));
    assert!(
        app.sheet_sets.sheet_set.collapsed.contains(&walls),
        "an arrow does not open the subset"
    );
    press(&mut app, ArrowKey::Up, 3);
    assert_eq!(sheet(&app), Some(set.as_str()), "the first row: Up stops");
    assert_eq!(app.tabs.len(), tabs, "an arrow opens no drawing");
}

#[test]
fn the_sheet_tree_keeps_its_row_with_no_click_on_another_page_or_under_a_dialog() {
    let (mut app, [set, walls, ..]) = sheet_app();
    app.sheet_sets.sheet_set.selected = Some(set.clone());
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(sheet(&app), Some(set.as_str()), "no click yet");
    sheet_msg(&mut app, SheetSetMsg::Select(set.clone()));
    sheet_msg(&mut app, SheetSetMsg::Tab(SsmTab::ModelViews));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(sheet(&app), Some(set.as_str()), "the tree is not shown");
    sheet_msg(&mut app, SheetSetMsg::Tab(SsmTab::SheetList));
    app.sheet_sets.sheet_set.dialog = Some(SsDialog::Confirm(0, walls.clone(), String::new()));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(sheet(&app), Some(set.as_str()), "a question is open");
    app.sheet_sets.sheet_set.dialog = None;
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(sheet(&app), Some(walls.as_str()));
}

#[test]
fn the_sheet_tree_scrolls_to_the_row_reached() {
    let (mut app, [set, ..]) = sheet_app();
    sheet_msg(&mut app, SheetSetMsg::Select(set));
    // The heading and five rows, 20 high.
    let view = ListView {
        height: 60.0,
        ..at_top(120.0)
    };
    sheet_msg(&mut app, SheetSetMsg::ListScrolled(view));
    let offset = |app: &OpenCADStudio| app.sheet_sets.sheet_set.list_keys.view.unwrap().offset;
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(offset(&app), 0.0, "the subset is in view");
    press(&mut app, ArrowKey::Down, 1);
    assert!(offset(&app) > 15.0, "the fourth row with the heading");
}

#[test]
fn a_click_on_a_sheet_gives_the_tree_the_keys() {
    let (mut app, [_, _, one, two, _]) = sheet_app();
    let label = document::sheet_set::number_and_title(
        app.sheet_sets.sheet_set.db().unwrap().find(&one).unwrap(),
    );
    let view = sheet_set::view(&app.sheet_sets.sheet_set, 300.0, Chrome::default());
    for message in clicked(view, &label) {
        send(&mut app, message);
    }
    assert_eq!(sheet(&app), Some(one.as_str()));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(sheet(&app), Some(two.as_str()));
}

// ── Point Cloud Manager ─────────────────────────────────────────────────────

/// A drawing with the point clouds `North` and `South`, whose files are not
/// read (no scans), and the open palette; their keys.
fn cloud_app() -> (OpenCADStudio, [String; 2]) {
    let mut app = new_app();
    let keys = open_clouds(&mut app);
    (app, keys)
}

fn open_clouds(app: &mut OpenCADStudio) -> [String; 2] {
    let keys = ["North", "South"].map(|name| {
        let data = PointCloudExData {
            class_version: 1,
            extents_min: Vector3::ZERO,
            extents_max: Vector3::new(1.0, 1.0, 1.0),
            ucs_origin: Vector3::ZERO,
            ucs_x_direction: Vector3::new(1.0, 0.0, 0.0),
            ucs_y_direction: Vector3::new(0.0, 1.0, 0.0),
            ucs_z_direction: Vector3::new(0.0, 0.0, 1.0),
            locked: false,
            definition_handle: Handle::NULL,
            reactor_handle: Handle::NULL,
            name: name.to_string(),
            show_intensity: false,
            show_cropping: true,
            hidden_scans: Vec::new(),
            hidden_regions: Vec::new(),
            stylization_type: 1,
            intensity_color_scheme: String::new(),
            current_color_scheme: String::new(),
            classification_color_scheme: String::new(),
            elevation_min: 0.0,
            elevation_max: 0.0,
            intensity_min: 0,
            intensity_max: 100,
            intensity_out_of_range_behavior: 1,
            elevation_out_of_range_behavior: 1,
            elevation_apply_to_fixed_range: false,
            intensity_as_gradient: true,
            elevation_as_gradient: false,
            croppings: Vec::new(),
        };
        let i = app.active_tab;
        let handle = app.tabs[i]
            .scene
            .add_entity(EntityType::Extended(Box::new(ExtendedEntity {
                common: document::entities::EntityCommon::new(),
                data: ExtendedEntityData::PointCloudEx(data),
            })));
        format!("{:X}", handle.value())
    });
    let _ = app.run_command_line("POINTCLOUDMANAGER");
    keys
}

fn cloud_msg(app: &mut OpenCADStudio, message: PcManagerMsg) {
    send(app, Message::PcManager(message));
}

fn cloud(app: &OpenCADStudio) -> Option<&str> {
    app.palettes.pc_manager.selected.as_deref()
}

#[test]
fn the_cloud_tree_steps_through_the_rows_shown_and_stops_at_the_ends() {
    let (mut app, [north, south]) = cloud_app();
    let revision = app.tabs[app.active_tab].edit_revision;
    cloud_msg(&mut app, PcManagerMsg::Select(north.clone()));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(cloud(&app), Some(format!("{north}/regions").as_str()));
    press(&mut app, ArrowKey::Down, 6);
    assert_eq!(cloud(&app), Some(format!("{south}/scans").as_str()));
    press(&mut app, ArrowKey::Down, 9);
    assert_eq!(cloud(&app), Some("floating"), "the last row: Down stops");
    cloud_msg(&mut app, PcManagerMsg::CollapseAll);
    cloud_msg(&mut app, PcManagerMsg::Select(south));
    press(&mut app, ArrowKey::Up, 1);
    assert_eq!(cloud(&app), Some(north.as_str()), "over the folded rows");
    press(&mut app, ArrowKey::Up, 5);
    assert_eq!(cloud(&app), Some("fixed"), "the first row: Up stops");
    assert_eq!(
        app.tabs[app.active_tab].edit_revision, revision,
        "an arrow flips no switch"
    );
}

#[test]
fn the_cloud_tree_follows_the_search_and_typing_in_it_takes_the_keys() {
    let (mut app, [north, south]) = cloud_app();
    cloud_msg(&mut app, PcManagerMsg::Select(north.clone()));
    cloud_msg(&mut app, PcManagerMsg::Search("region".into()));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(cloud(&app), Some(north.as_str()), "the search has the keys");
    // Each cloud with its Regions row only.
    cloud_msg(&mut app, PcManagerMsg::Select(format!("{north}/regions")));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(cloud(&app), Some(south.as_str()));
}

#[test]
fn the_cloud_tree_scrolls_to_the_row_reached() {
    let (mut app, [north, _]) = cloud_app();
    cloud_msg(&mut app, PcManagerMsg::Select(north));
    cloud_msg(&mut app, PcManagerMsg::ListScrolled(at_top(225.0)));
    press(&mut app, ArrowKey::Down, 8);
    let offset = app.palettes.pc_manager.list_keys.view.unwrap().offset;
    assert!(
        (120.0..=130.0).contains(&offset),
        "the last row is at the foot: {offset}"
    );
}

#[test]
fn a_click_on_a_cloud_gives_the_tree_the_keys() {
    let (mut app, [north, _]) = cloud_app();
    let view = pc_manager::view(
        &app.palettes.pc_manager,
        &app.tabs[app.active_tab].scene.session.document,
        &[],
        app.pc_manager_views(app.active_tab),
        300.0,
        Chrome::default(),
    );
    for message in clicked(view, "North") {
        send(&mut app, message);
    }
    assert_eq!(cloud(&app), Some(north.as_str()));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(cloud(&app), Some(format!("{north}/regions").as_str()));
}

// ── Geometry Cleanup ────────────────────────────────────────────────────────

/// A drawing with `walls` walls, each with a line past it and a line short
/// of it, scanned in the open palette; the lines. The tree lists all the
/// overshoots and then all the undershoots, the scan does not.
fn cleanup_app(walls: usize) -> OpenCADStudio {
    let mut app = new_app();
    open_cleanup(&mut app, walls);
    app
}

fn open_cleanup(app: &mut OpenCADStudio, walls: usize) {
    let i = app.active_tab;
    let mut handles = Vec::new();
    for n in 0..walls {
        let x = 1000.0 * n as f64;
        for (a, b) in [
            ([10.0, -100.0], [10.0, 100.0]),
            ([0.0, 50.0], [10.4, 50.0]),
            ([0.0, -50.0], [9.7, -50.0]),
        ] {
            handles.push(
                app.tabs[i]
                    .scene
                    .add_entity(EntityType::Line(Line::from_points(
                        Vector3::new(x + a[0], a[1], 0.0),
                        Vector3::new(x + b[0], b[1], 0.0),
                    ))),
            );
        }
    }
    let _ = app.dispatch_command("GEOMETRYCLEANUPOPEN");
    let list: Vec<String> = handles.iter().map(|h| format!("{:X}", h.value())).collect();
    let _ = app.dispatch_command(&format!("_GEOMETRYCLEANUPSCAN {}", list.join(",")));
}

fn cleanup_msg(app: &mut OpenCADStudio, message: GeometryCleanupMsg) {
    send(app, Message::GeometryCleanup(message));
}

fn error_rows(app: &OpenCADStudio) -> Vec<usize> {
    let palette = &app.palettes.geometry_cleanup;
    geometry_cleanup::rows(palette, palette.scan.as_ref().unwrap())
}

fn picked(app: &OpenCADStudio) -> Option<usize> {
    app.palettes.geometry_cleanup.picked
}

#[test]
fn the_error_list_steps_in_the_order_of_the_tree_and_shows_the_error() {
    let mut app = cleanup_app(2);
    let rows = error_rows(&app);
    assert_eq!(rows.len(), 4, "two overshoots and two undershoots");
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(rows[1]));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(picked(&app), Some(rows[2]), "into the next type");
    let finding = app
        .palettes
        .geometry_cleanup
        .scan
        .as_ref()
        .unwrap()
        .findings[rows[2]];
    assert!(
        app.tabs[app.active_tab]
            .scene
            .session
            .selection_set
            .selected
            .contains(&finding.handle),
        "the object of the error is selected, as after a click"
    );
    press(&mut app, ArrowKey::Down, 5);
    assert_eq!(picked(&app), Some(rows[3]), "the last error: Down stops");
    // With the undershoots folded, the last overshoot is the last row.
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(rows[1]));
    cleanup_msg(&mut app, GeometryCleanupMsg::Fold(ErrorType::Undershoot));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(
        picked(&app),
        Some(rows[1]),
        "the folded errors are not reached"
    );
    press(&mut app, ArrowKey::Up, 5);
    assert_eq!(picked(&app), Some(rows[0]), "the first error: Up stops");
}

#[test]
fn the_error_list_keeps_its_error_before_a_click_and_under_the_settings() {
    let mut app = cleanup_app(2);
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(picked(&app), None, "no click yet");
    let rows = error_rows(&app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(rows[0]));
    cleanup_msg(&mut app, GeometryCleanupMsg::OpenSettings);
    assert!(app.palettes.geometry_cleanup.dialog.is_some());
    let _ = app.panel_lists_arrow(ArrowKey::Down);
    assert_eq!(picked(&app), Some(rows[0]));
}

#[test]
fn the_error_list_scrolls_to_the_error_reached_and_builds_its_line() {
    let mut app = cleanup_app(30);
    let rows = error_rows(&app);
    cleanup_msg(&mut app, GeometryCleanupMsg::Pick(rows[0]));
    cleanup_msg(
        &mut app,
        GeometryCleanupMsg::Scrolled {
            offset: 0.0,
            height: 100.0,
        },
    );
    press(&mut app, ArrowKey::Down, 40);
    let palette = &app.palettes.geometry_cleanup;
    let lines = geometry_cleanup::lines(palette, palette.scan.as_ref().unwrap());
    let at = lines
        .iter()
        .position(|line| *line == geometry_cleanup::Line::Error(rows[40]))
        .unwrap();
    let top: f32 = lines[..at].iter().map(|line| line.height()).sum();
    let (offset, height) = palette.scroll;
    assert!(
        (offset + height - (top + lines[at].height())).abs() < 0.01,
        "the error is at the foot of the list"
    );
    assert!(geometry_cleanup::shown_lines(&lines, offset, height)
        .range
        .contains(&at));
    press(&mut app, ArrowKey::Up, 2);
    assert_eq!(
        app.palettes.geometry_cleanup.scroll.0, offset,
        "a row in view does not scroll"
    );
}

#[test]
fn a_click_on_an_error_gives_the_list_the_keys() {
    let mut app = cleanup_app(2);
    let rows = error_rows(&app);
    let palette = &app.palettes.geometry_cleanup;
    let [x, y] = palette.scan.as_ref().unwrap().findings[rows[0]].location;
    let tab = app.tabs[app.active_tab].id;
    let view = geometry_cleanup::view(palette, tab, 500.0, Chrome::default());
    for message in clicked(view, &format!("{x:.4}, {y:.4}")) {
        send(&mut app, message);
    }
    assert_eq!(picked(&app), Some(rows[0]));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(picked(&app), Some(rows[1]));
}

// ── Traverse Editor ─────────────────────────────────────────────────────────

/// The open editor with a start point, three lines and the empty last row.
fn traverse_app() -> OpenCADStudio {
    let mut app = new_app();
    open_traverse(&mut app);
    app
}

fn open_traverse(app: &mut OpenCADStudio) {
    app.open_traverse_editor();
    let line = |angle: &str| Row {
        side: Side::Line,
        angle: angle.into(),
        distance: "50".into(),
        ..Default::default()
    };
    app.palettes.traverse.rows = vec![
        Row {
            side: Side::Point,
            occupied: "0,0".into(),
            ..Default::default()
        },
        line("N45E"),
        line("S45E"),
        line("N10E"),
    ];
    send(app, Message::Traverse(TraverseMsg::Commit));
    assert_eq!(app.palettes.traverse.rows.len(), 5);
}

fn traverse_msg(app: &mut OpenCADStudio, message: TraverseMsg) {
    send(app, Message::Traverse(message));
}

fn traverse_row(app: &OpenCADStudio) -> usize {
    app.palettes.traverse.selected
}

#[test]
fn the_traverse_rows_step_and_stop_at_the_ends() {
    let mut app = traverse_app();
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(traverse_row(&app), 0, "no click yet");
    traverse_msg(&mut app, TraverseMsg::Select(2));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(traverse_row(&app), 3);
    press(&mut app, ArrowKey::Down, 4);
    assert_eq!(traverse_row(&app), 4, "the last row: Down stops");
    press(&mut app, ArrowKey::Up, 7);
    assert_eq!(traverse_row(&app), 0, "the first row: Up stops");
}

#[test]
fn a_traverse_step_zooms_to_the_row_as_a_click_does() {
    let mut app = traverse_app();
    traverse_msg(&mut app, TraverseMsg::Zoom(ZoomMode::CurrentRow));
    let camera = |app: &OpenCADStudio| {
        let camera = app.tabs[app.active_tab].scene.view_state.camera.borrow();
        (camera.target, camera.distance)
    };
    traverse_msg(&mut app, TraverseMsg::Select(2));
    let by_click = camera(&app);
    traverse_msg(&mut app, TraverseMsg::Select(1));
    assert_ne!(camera(&app), by_click);
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(camera(&app), by_click);
}

#[test]
fn an_arrow_in_an_open_cell_does_not_leave_its_row() {
    let mut app = traverse_app();
    traverse_msg(&mut app, TraverseMsg::Select(1));
    // A click in a cell sends the app nothing.
    let mut cell = Field::new();
    cell.focus();
    let mut field = Some((cell_id(2, Cell::Distance), cell));
    send_with(&mut app, arrow(ArrowKey::Down), &mut field);
    assert_eq!(traverse_row(&app), 1, "the cell has the cursor");
    field.as_mut().unwrap().1.unfocus();
    send_with(&mut app, arrow(ArrowKey::Down), &mut field);
    assert_eq!(traverse_row(&app), 2, "the cursor left the cell");
    // Text typed in a cell, or a cell opened with its row.
    traverse_msg(&mut app, TraverseMsg::Edit(2, Cell::Distance, "60".into()));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(traverse_row(&app), 2);
    traverse_msg(&mut app, TraverseMsg::Focus(1, Cell::Angle));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(traverse_row(&app), 1);
}

#[test]
fn the_traverse_rows_scroll_to_the_row_reached() {
    let mut app = traverse_app();
    traverse_msg(&mut app, TraverseMsg::Select(0));
    // Five rows 24 high, two in view, scrolled sideways.
    let view = ListView {
        height: 48.0,
        ..at_top(120.0)
    };
    traverse_msg(&mut app, TraverseMsg::RowsScrolled(30.0, view));
    let offset = |app: &OpenCADStudio| app.palettes.traverse.list_keys.view.unwrap().offset;
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(offset(&app), 0.0);
    press(&mut app, ArrowKey::Down, 1);
    assert!(
        (23.0..=26.0).contains(&offset(&app)),
        "the third row is at the foot: {}",
        offset(&app)
    );
}

#[test]
fn a_click_on_a_traverse_row_gives_it_the_keys_and_one_in_a_cell_sends_nothing() {
    let mut app = traverse_app();
    let view = traverse_editor::view(&app.palettes.traverse, 1400.0, Chrome::default());
    for message in clicked(view, "2") {
        send(&mut app, message);
    }
    assert_eq!(traverse_row(&app), 1);
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(traverse_row(&app), 2);

    let view = traverse_editor::view(&app.palettes.traverse, 1400.0, Chrome::default());
    let mut ui = iced_test::simulator::Simulator::with_size(
        iced::Settings::default(),
        (1400.0, 600.0),
        view,
    );
    ui.click(iced_test::selector::id(cell_id(1, Cell::Distance)))
        .expect("the cell");
    ui.find(iced_test::selector::is_focused())
        .expect("the cell has the cursor");
    assert!(!ui
        .into_messages()
        .any(|message| matches!(message, Message::Traverse(TraverseMsg::Select(_)))));
}

// ── Design Center ───────────────────────────────────────────────────────────

/// A list of `rows` rows of 20 that shows its first two.
fn two_rows_of(rows: usize) -> ListView {
    ListView {
        offset: 0.0,
        height: 40.0,
        content: 20.0 * rows as f32,
    }
}

/// The panel open with three open drawings, the last one picked.
fn with_design_center() -> OpenCADStudio {
    let mut app = new_app();
    let _ = app.update(Message::Tab(TabMsg::New));
    let _ = app.update(Message::Tab(TabMsg::New));
    app.open_design_center();
    assert_eq!(center(&app).sources.len(), 3);
    app
}

fn center(app: &OpenCADStudio) -> &design_center::State {
    app.dialogs.design_center.as_ref().unwrap()
}

fn center_msg(app: &mut OpenCADStudio, msg: DesignCenterMsg) {
    let _ = app.update(Message::DesignCenter(msg));
}

#[test]
fn design_center_drawings_step_with_their_items_and_stop_at_the_ends() {
    let mut app = with_design_center();
    // Only the second drawing has this layer.
    let design_center::Source::Tab(second) = center(&app).sources[1].1 else {
        panic!("an open drawing");
    };
    let tab = app.tabs.iter_mut().find(|tab| tab.id == second).unwrap();
    let layer = document::tables::Layer::new("Second");
    tab.scene.session.document.layers.add(layer).unwrap();

    center_msg(&mut app, DesignCenterMsg::Source(0));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(center(&app).source, 1);
    assert!(center(&app).items.iter().any(|item| item == "Second"));
    press(&mut app, ArrowKey::Down, 1);
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(center(&app).source, 2, "the last drawing: Down stops");
    for _ in 0..3 {
        press(&mut app, ArrowKey::Up, 1);
    }
    assert_eq!(center(&app).source, 0, "the first drawing: Up stops");
}

#[test]
fn design_center_keys_belong_to_the_list_clicked_last() {
    let mut app = with_design_center();
    center_msg(&mut app, DesignCenterMsg::Source(0));
    center_msg(&mut app, DesignCenterMsg::Kind(0));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!((center(&app).source, center(&app).kind), (0, 1));
    for _ in 0..design_center::KINDS.len() {
        press(&mut app, ArrowKey::Down, 1);
    }
    assert_eq!(center(&app).kind, design_center::KINDS.len() - 1);
    center_msg(&mut app, DesignCenterMsg::Source(0));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(
        (center(&app).source, center(&app).kind),
        (1, design_center::KINDS.len() - 1)
    );
}

#[test]
fn a_pick_among_the_design_center_items_takes_the_keys_from_the_lists() {
    let mut app = with_design_center();
    center_msg(&mut app, DesignCenterMsg::Kind(0));
    let picked = std::collections::BTreeSet::from(["X".to_string()]);
    center_msg(&mut app, DesignCenterMsg::Toggle("X".into()));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(center(&app).kind, 0);
    assert_eq!(center(&app).picked, picked, "an arrow picks nothing");
}

#[test]
fn design_center_needs_a_click_and_the_drawing_takes_the_keys_back() {
    let mut app = with_design_center();
    let (source, kind) = (center(&app).source, center(&app).kind);
    press(&mut app, ArrowKey::Up, 1);
    assert_eq!((center(&app).source, center(&app).kind), (source, kind));
    for away in [
        Message::Viewport(ViewportMsg::LeftPress),
        Message::CommandInput("L".into()),
    ] {
        center_msg(&mut app, DesignCenterMsg::Kind(0));
        let _ = app.update(away);
        press(&mut app, ArrowKey::Down, 1);
        assert_eq!(center(&app).kind, 0);
    }
}

#[test]
fn design_center_lists_scroll_each_to_its_own_row() {
    let mut app = with_design_center();
    let kinds = design_center::KINDS.len();
    center_msg(
        &mut app,
        DesignCenterMsg::SourceListScrolled(two_rows_of(3)),
    );
    center_msg(
        &mut app,
        DesignCenterMsg::KindListScrolled(two_rows_of(kinds)),
    );
    let offsets = |app: &OpenCADStudio| {
        (
            center(app).source_keys.view.unwrap().offset,
            center(app).kind_keys.view.unwrap().offset,
        )
    };
    center_msg(&mut app, DesignCenterMsg::Source(0));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(offsets(&app), (0.0, 0.0), "the second row is in view");
    press(&mut app, ArrowKey::Down, 1);
    let (source, kind) = offsets(&app);
    assert!(source > 0.0 && kind == 0.0);
    center_msg(&mut app, DesignCenterMsg::Kind(1));
    press(&mut app, ArrowKey::Down, 1);
    assert!(offsets(&app).1 > 0.0);
    assert_eq!(offsets(&app).0, source);
    // The command again, with the panel open: its lists stay scrolled.
    let before = offsets(&app);
    app.open_design_center();
    assert_eq!(offsets(&app), before);
    assert!(!center(&app).kind_keys.active);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_arrows_work_in_the_design_centers_own_window() {
    use crate::app::tool_windows::Detached;
    let mut app = with_design_center();
    app.windows.main_window = Some(iced::window::Id::unique());
    app.windows.main_window_at = Some(iced::Point::ORIGIN);
    let _ = app.detach_panel(PanelId::DesignCenter);
    let _ = app.update_root(Message::Noop);
    let window = app
        .windows
        .os_windows
        .iter()
        .find(|window| window.content == Detached::Panel(PanelId::DesignCenter))
        .expect("its own window")
        .id;
    let messages = clicked(
        app.os_window_view(window).expect("the panel"),
        &crate::tr!("rename-dialog", "blocks"),
    );
    for message in messages {
        let _ = app.update_root(message);
    }
    assert_eq!(center(&app).kind, 0, "the click picked the first kind");
    let _ = app.os_window_key(window, "ARROWDOWN".into());
    assert_eq!(center(&app).kind, 1);
    let _ = app.os_window_key(window, "ARROWUP".into());
    assert_eq!(center(&app).kind, 0);
}

// ── All ─────────────────────────────────────────────────────────────────────

/// Opens the Layer manager on the layers `0` and `WALLS`.
fn open_layers(app: &mut OpenCADStudio) {
    let walls = document::tables::Layer::new("WALLS");
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    document.layers.add(walls).unwrap();
    app.refresh_layer_panel();
    app.open_layers_pallet();
}

/// Opens the Files palette on the new folder `dir` with two drawings.
fn open_files(app: &mut OpenCADStudio, dir: &std::path::Path) {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    for name in ["A.dwg", "B.dwg"] {
        std::fs::write(dir.join(name), b"").unwrap();
    }
    app.set_files_palette(true);
    let _ = app.on_files_palette(FilesMsg::Picked(Ok(dir.to_path_buf())));
}

/// Opens External References on the images `a.png` and `b.png`.
fn open_references(app: &mut OpenCADStudio) {
    use document::objects::{ImageDefinition, ObjectType};
    let i = app.active_tab;
    for name in ["a.png", "b.png"] {
        let document = &mut app.tabs[i].scene.session.document;
        let handle = document.allocate_handle();
        let mut definition = ImageDefinition::with_dimensions(name.to_string(), 8, 8);
        definition.handle = handle;
        document
            .objects
            .insert(handle, ObjectType::ImageDefinition(definition));
    }
    app.panels_shown.show_external_references = true;
    app.dock_open_at_default(PanelId::ExternalReferences);
    app.refresh_xref_manager();
    app.xref_ui.xref_manager.sort = Some((0, true));
}

/// What each panel has selected.
fn selections(app: &OpenCADStudio) -> Vec<(PanelId, String)> {
    let references = &app.xref_ui.xref_manager;
    vec![
        (
            PanelId::Layers,
            format!("{:?}", app.tabs[app.active_tab].layers.selected),
        ),
        (
            PanelId::Files,
            format!("{:?}", app.palettes.files_palette.selected),
        ),
        (
            PanelId::ExternalReferences,
            format!("{:?}", references.anchor),
        ),
        (PanelId::SheetSetManager, format!("{:?}", sheet(app))),
        (PanelId::PointCloudManager, format!("{:?}", cloud(app))),
        (PanelId::GeometryCleanup, format!("{:?}", picked(app))),
        (PanelId::TraverseEditor, traverse_row(app).to_string()),
        (
            PanelId::DesignCenter,
            format!("{:?}", (center(app).source, center(app).kind)),
        ),
        (PanelId::Laywalk, format!("{:?}", walked(app))),
    ]
}

/// The layers selected in the open Layer Walk.
fn walked(app: &OpenCADStudio) -> &[String] {
    let walk = app.tabs[app.active_tab].layer_walk.as_ref();
    &walk.expect("the walk").selected
}

/// A click on the row of layer `0` in the Layer Walk.
fn walk_click() -> Message {
    Message::Laywalk(LayerWalkMsg::RowClick {
        name: "0".into(),
        ctrl: false,
        shift: false,
    })
}

#[test]
fn only_the_panel_clicked_last_moves() {
    let dir = std::env::temp_dir().join(format!("ocs-panel-list-keys-{}", std::process::id()));
    let mut app = new_app();
    open_layers(&mut app);
    open_files(&mut app, &dir);
    open_references(&mut app);
    let [set, ..] = open_sheets(&mut app);
    let [cloud, _] = open_clouds(&mut app);
    open_traverse(&mut app);
    app.open_design_center();
    open_cleanup(&mut app, 2);
    app.open_layer_walk();
    let error = error_rows(&app)[0];
    let reference = {
        let manager = &app.xref_ui.xref_manager;
        let entry = manager.entries.iter().find(|e| e.saved_path == "a.png");
        let entry = entry.expect("the image");
        XrefRowId::of(entry.key, &entry.saved_path)
    };
    // A click on the first row of each list.
    let clicks = [
        (
            PanelId::Layers,
            Message::Layer(LayerMsg::Select("0".into())),
        ),
        (
            PanelId::Files,
            Message::FilesPalette(FilesMsg::Press(dir.join("A.dwg"))),
        ),
        (
            PanelId::ExternalReferences,
            Message::Xref(XrefMsg::ManagerSelect(reference)),
        ),
        (
            PanelId::SheetSetManager,
            Message::SheetSet(SheetSetMsg::Select(set)),
        ),
        (
            PanelId::PointCloudManager,
            Message::PcManager(PcManagerMsg::Select(cloud)),
        ),
        (
            PanelId::GeometryCleanup,
            Message::GeometryCleanup(GeometryCleanupMsg::Pick(error)),
        ),
        (
            PanelId::TraverseEditor,
            Message::Traverse(TraverseMsg::Select(0)),
        ),
        (
            PanelId::DesignCenter,
            Message::DesignCenter(DesignCenterMsg::Kind(0)),
        ),
        (PanelId::Laywalk, walk_click()),
    ];
    // Down the list and back, so each panel follows one before it and one
    // after it.
    for (panel, click) in clicks.iter().chain(clicks.iter().rev()) {
        send(&mut app, click.clone());
        let before = selections(&app);
        press(&mut app, ArrowKey::Down, 1);
        let moved: Vec<PanelId> = before
            .iter()
            .zip(selections(&app))
            .filter(|(before, after)| **before != *after)
            .map(|(before, _)| before.0)
            .collect();
        assert_eq!(moved, [*panel]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_panel_of_another_drawing_does_not_come_back_with_the_keys() {
    let (mut app, [set, walls, ..]) = sheet_app();
    open_layers(&mut app);
    let first = app.active_tab;
    send(&mut app, Message::Layer(LayerMsg::Select("0".into())));
    send(&mut app, Message::Tab(TabMsg::New));
    assert_ne!(app.active_tab, first);
    sheet_msg(&mut app, SheetSetMsg::Select(set));
    send(&mut app, Message::Tab(TabMsg::Switch(first)));
    assert_eq!(app.active_tab, first);
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(sheet(&app), Some(walls.as_str()));
}

#[test]
fn a_click_in_the_drawing_and_closing_the_panel_hand_the_arrows_back() {
    let (mut app, [set, ..]) = sheet_app();
    sheet_msg(&mut app, SheetSetMsg::Select(set.clone()));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(sheet(&app), Some(set.as_str()));
    sheet_msg(&mut app, SheetSetMsg::Select(set.clone()));
    let _ = app.update(Message::CommandInput("L".into()));
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(sheet(&app), Some(set.as_str()));
    sheet_msg(&mut app, SheetSetMsg::Select(set.clone()));
    app.show_sheet_set_manager(false);
    app.show_sheet_set_manager(true);
    press(&mut app, ArrowKey::Down, 1);
    assert_eq!(
        sheet(&app),
        Some(set.as_str()),
        "opened again, no click yet"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_arrows_work_in_a_window_of_its_own() {
    use crate::app::tool_windows::Detached;
    let (mut app, [set, walls, ..]) = sheet_app();
    app.windows.main_window = Some(iced::window::Id::unique());
    app.windows.main_window_at = Some(iced::Point::ORIGIN);
    let _ = app.detach_panel(PanelId::SheetSetManager);
    let _ = app.update_root(Message::Noop);
    let window = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.content == Detached::Panel(PanelId::SheetSetManager))
        .expect("its own window")
        .id;
    sheet_msg(&mut app, SheetSetMsg::Select(set.clone()));
    let _ = app.os_window_key(window, "ARROWDOWN".into());
    assert_eq!(sheet(&app), Some(walls.as_str()));
    let _ = app.os_window_key(window, "ARROWUP".into());
    assert_eq!(sheet(&app), Some(set.as_str()));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_arrows_walk_the_layers_in_the_layer_walks_own_window() {
    use crate::app::tool_windows::Detached;
    let mut app = new_app();
    open_layers(&mut app);
    app.open_layer_walk();
    app.windows.main_window = Some(iced::window::Id::unique());
    app.windows.main_window_at = Some(iced::Point::ORIGIN);
    let _ = app.detach_panel(PanelId::Laywalk);
    let _ = app.update_root(Message::Noop);
    let window = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.content == Detached::Panel(PanelId::Laywalk))
        .expect("its own window")
        .id;
    send(&mut app, walk_click());
    let _ = app.os_window_key(window, "ARROWDOWN".into());
    assert_ne!(walked(&app), ["0"]);
    let _ = app.os_window_key(window, "ARROWUP".into());
    assert_eq!(walked(&app), ["0"]);
}
