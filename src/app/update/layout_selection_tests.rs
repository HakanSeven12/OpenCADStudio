//! Layout tabs selected with Ctrl+click and Shift+click, and the actions on
//! all of them.

use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::LayoutMsg;
use crate::ui::window::layout_manager::LayoutManagerMsg;
use crate::ui::window::plot::{PlotDlgMsg, PlotMsg};
use document::{entities::Line, EntityType};

/// A drawing with the layouts `names` and no other, Model open.
fn with_layouts(names: &[&str]) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    add_layouts(&mut app, names);
    app
}

fn add_layouts(app: &mut OpenCADStudio, names: &[&str]) {
    for name in names {
        let _ = app.create_layout_named(Some(name.to_string()));
    }
    for name in layouts(app) {
        if name != "Model" && !names.contains(&name.as_str()) {
            send(app, LayoutMsg::Delete(name));
        }
    }
    send(app, LayoutMsg::Switch("Model".into()));
    app.tabs[app.active_tab].history.end_command_run();
}

/// As the window does it: the message, then what follows each one.
fn send(app: &mut OpenCADStudio, msg: LayoutMsg) {
    let _ = app.update_root(Message::Layout(msg));
}

fn dialog(app: &mut OpenCADStudio, msg: PlotDlgMsg) {
    let msg = Message::Plot(PlotMsg::Dlg(msg));
    let _ = app.update_root(Message::ToolWindow(ModalKind::Plot, Box::new(msg)));
}

fn click(app: &mut OpenCADStudio, name: &str) {
    send(app, LayoutMsg::TabPress(name.into()));
}

fn ctrl_click(app: &mut OpenCADStudio, name: &str) {
    app.keys.ctrl_down = true;
    click(app, name);
    app.keys.ctrl_down = false;
}

fn shift_click(app: &mut OpenCADStudio, name: &str) {
    app.keys.shift_down = true;
    click(app, name);
    app.keys.shift_down = false;
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| name.to_string()).collect()
}

fn layouts(app: &OpenCADStudio) -> Vec<String> {
    app.tabs[app.active_tab].scene.layout_names()
}

fn open_layout(app: &OpenCADStudio) -> &str {
    &app.tabs[app.active_tab].scene.session.current_layout
}

fn selected(app: &OpenCADStudio) -> Vec<String> {
    app.tabs[app.active_tab]
        .layout_selection
        .names(&layouts(app)[1..])
}

fn add_line(app: &mut OpenCADStudio) {
    let i = app.active_tab;
    let line = Line::from_coords(0.0, 0.0, 0.0, 1.0, 1.0, 0.0);
    app.tabs[i].scene.add_entity(EntityType::Line(line));
}

fn lines(app: &OpenCADStudio) -> usize {
    let document = &app.tabs[app.active_tab].scene.session.document;
    document
        .entities()
        .filter(|entity| matches!(entity, EntityType::Line(_)))
        .count()
}

#[test]
fn ctrl_click_and_shift_click_select_and_open_nothing() {
    let mut app = with_layouts(&["A", "B", "C", "D"]);
    click(&mut app, "A");
    assert_eq!(open_layout(&app), "A");
    assert!(selected(&app).is_empty());

    ctrl_click(&mut app, "C");
    assert_eq!(selected(&app), ["A", "C"]);
    shift_click(&mut app, "D");
    assert_eq!(selected(&app), ["C", "D"]);
    assert_eq!(open_layout(&app), "A");

    click(&mut app, "B");
    assert_eq!(open_layout(&app), "B");
    assert!(selected(&app).is_empty());
}

#[test]
fn a_right_click_on_a_tab_not_selected_clears() {
    let mut app = with_layouts(&["A", "B", "C"]);
    click(&mut app, "A");
    ctrl_click(&mut app, "C");
    send(&mut app, LayoutMsg::TabRightPress("C".into()));
    assert_eq!(selected(&app), ["A", "C"]);
    send(&mut app, LayoutMsg::TabRightPress("B".into()));
    assert!(selected(&app).is_empty());
    assert_eq!(open_layout(&app), "A");
}

/// Undo brings them back with what was on them, and not selected: the next
/// Delete must not take them by surprise.
#[test]
fn delete_of_several_is_one_undo_step() {
    let mut app = with_layouts(&["A", "B", "C", "D"]);
    for sheet in ["B", "C"] {
        send(&mut app, LayoutMsg::Switch(sheet.into()));
        add_line(&mut app);
    }
    click(&mut app, "B");
    app.tabs[app.active_tab].history.end_command_run();
    shift_click(&mut app, "C");
    assert_eq!(selected(&app), ["B", "C"]);

    send(&mut app, LayoutMsg::DeleteMany(names(&["B", "C"])));
    app.tabs[app.active_tab].history.end_command_run();
    assert_eq!(layouts(&app), ["Model", "A", "D"]);
    assert_eq!(lines(&app), 0);
    assert_eq!(open_layout(&app), "Model");

    app.undo_steps(1);
    app.drop_gone_layout_tabs();
    assert_eq!(layouts(&app), ["Model", "A", "B", "C", "D"]);
    assert_eq!(lines(&app), 2);
    assert!(selected(&app).is_empty());
}

#[test]
fn delete_of_other_layouts_keeps_the_open_one() {
    let mut app = with_layouts(&["A", "B", "C"]);
    click(&mut app, "A");
    send(&mut app, LayoutMsg::DeleteMany(names(&["B", "C"])));
    assert_eq!(layouts(&app), ["Model", "A"]);
    assert_eq!(open_layout(&app), "A");
}

#[test]
fn delete_of_all_leaves_one_empty_layout() {
    let mut app = with_layouts(&["Layout1", "B", "C"]);
    for name in ["Layout1", "Model"] {
        click(&mut app, name);
    }
    shift_click(&mut app, "C");
    send(
        &mut app,
        LayoutMsg::DeleteMany(names(&["Layout1", "B", "C"])),
    );
    app.tabs[app.active_tab].history.end_command_run();
    assert_eq!(layouts(&app), ["Model", "Layout2"]);
    assert!(selected(&app).is_empty(), "that one is new");
    app.undo_steps(1);
    assert_eq!(layouts(&app), ["Model", "Layout1", "B", "C"]);
    // As if never opened, a save would reset its page setup.
    let scene = &app.tabs[app.active_tab].scene;
    assert!(!scene.layout_setup.unopened_layouts.contains("Layout1"));
}

#[test]
fn delete_of_nothing_there_is_no_change() {
    let mut app = with_layouts(&["A", "B"]);
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    send(&mut app, LayoutMsg::DeleteMany(names(&["Model", "Gone"])));
    assert_eq!(layouts(&app), ["Model", "A", "B"]);
    assert!(!app.tabs[i].dirty);
    assert!(app.tabs[i].history.pending.is_none());
}

#[test]
fn escape_clears_the_selection_when_no_command_runs() {
    let mut app = with_layouts(&["A", "B", "C"]);
    click(&mut app, "A");
    add_line(&mut app);
    let i = app.active_tab;
    let line = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .last()
        .unwrap()
        .common()
        .handle;
    ctrl_click(&mut app, "C");
    let _ = app.dispatch_command("LINE");
    assert!(app.tabs[i].active_cmd.is_some());
    let _ = app.on_command_escape();
    assert!(app.tabs[i].active_cmd.is_none());
    assert_eq!(selected(&app), ["A", "C"], "that Escape was the command's");

    app.tabs[i].scene.select_entity(line, true);
    let _ = app.on_command_escape();
    assert!(selected(&app).is_empty());
    let objects = |app: &OpenCADStudio| app.tabs[i].scene.session.selection_set.selected.len();
    assert_eq!(objects(&app), 1, "the objects wait for the next one");
    let _ = app.on_command_escape();
    assert_eq!(objects(&app), 0);
}

/// The selection window on the drawing is newer than the selected tabs.
#[test]
fn escape_leaves_the_tabs_while_a_selection_window_is_open() {
    let mut app = with_layouts(&["A", "B"]);
    click(&mut app, "A");
    ctrl_click(&mut app, "B");
    let i = app.active_tab;
    let corner = iced::Point::new(10.0, 10.0);
    app.tabs[i].scene.selection.borrow_mut().gesture.box_anchor = Some(corner);
    let _ = app.on_command_escape();
    let anchor = app.tabs[i].scene.selection.borrow().gesture.box_anchor;
    assert_eq!(anchor, None);
    assert_eq!(selected(&app), ["A", "B"]);
    let _ = app.on_command_escape();
    assert!(selected(&app).is_empty());
}

#[test]
fn a_layout_renamed_or_deleted_elsewhere_leaves_the_selection() {
    let mut app = with_layouts(&["A", "B", "C"]);
    click(&mut app, "A");
    shift_click(&mut app, "C");
    send(&mut app, LayoutMsg::RenameStart("B".into()));
    send(&mut app, LayoutMsg::RenameEdit("B1".into()));
    send(&mut app, LayoutMsg::RenameCommit);
    assert_eq!(layouts(&app), ["Model", "A", "B1", "C"]);
    assert_eq!(selected(&app), ["A", "C"]);

    app.layout_ui.layout_manager_selected = "C".into();
    let _ = app.update(Message::LayoutManager(LayoutManagerMsg::Delete));
    app.drop_gone_layout_tabs();
    assert_eq!(layouts(&app), ["Model", "A", "B1"]);
    app.undo_steps(1);
    assert_eq!(layouts(&app), ["Model", "A", "B1", "C"]);
    assert_eq!(selected(&app), ["A"]);
}

#[test]
fn each_drawing_has_its_own_selection() {
    let mut app = with_layouts(&["A", "B"]);
    ctrl_click(&mut app, "B");
    let first = app.active_tab;
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::New));
    add_layouts(&mut app, &["A", "B"]);
    assert_ne!(app.active_tab, first);
    assert!(selected(&app).is_empty());
    ctrl_click(&mut app, "A");
    app.active_tab = first;
    assert_eq!(selected(&app), ["B"]);
}

// ── Copy ──

#[test]
fn copy_of_several_is_one_undo_step() {
    let mut app = with_layouts(&["A", "B", "C"]);
    click(&mut app, "A");
    add_line(&mut app);
    set_sheet(&mut app, A3);
    let a3 = sheet(&app, "A");
    assert_eq!(a3.0, (297.0, 420.0));
    ctrl_click(&mut app, "C");
    app.tabs[app.active_tab].history.end_command_run();

    send(&mut app, LayoutMsg::CopyMany(names(&["A", "C"])));
    app.tabs[app.active_tab].history.end_command_run();
    assert_eq!(layouts(&app), ["Model", "A", "B", "C", "A (2)", "C (2)"]);
    assert_eq!(lines(&app), 2);
    assert_eq!(sheet(&app, "A (2)"), a3);
    assert_eq!(open_layout(&app), "A (2)");
    assert!(selected(&app).is_empty());

    app.undo_steps(1);
    assert_eq!(layouts(&app), ["Model", "A", "B", "C"]);
    assert_eq!(lines(&app), 1);
}

#[test]
fn copies_take_the_next_free_names() {
    let mut app = with_layouts(&["A", "A (2)"]);
    send(&mut app, LayoutMsg::CopyMany(names(&["A", "A (2)"])));
    assert_eq!(layouts(&app), ["Model", "A", "A (2)", "A (3)", "A (2) (2)"]);
}

// ── Plot ──

/// Print All opens with the selected layouts ticked, an empty one too; opened
/// by its own command it ticks what it always did.
#[test]
fn plot_of_several_ticks_only_those() {
    let mut app = with_layouts(&["A", "B"]);
    // Never opened, so it has no viewport yet.
    let _ = app.tabs[app.active_tab].scene.add_layout("C");
    for name in ["A", "B"] {
        send(&mut app, LayoutMsg::Switch(name.into()));
        add_line(&mut app);
    }
    send(&mut app, LayoutMsg::PlotMany(names(&["B", "C"])));
    assert!(app.dialog_open(ModalKind::PrintAll));
    assert_eq!(open_layout(&app), "B");
    let ticked = |app: &OpenCADStudio| -> Vec<String> {
        let list = app.print_all.print_all_layouts.iter();
        list.filter(|(_, on)| *on)
            .map(|(name, _)| name.clone())
            .collect()
    };
    assert_eq!(app.print_all.print_all_layouts.len(), 3);
    assert_eq!(ticked(&app), ["B", "C"]);

    let _ = app.on_print_all_open();
    assert_eq!(ticked(&app), ["A", "B"]);
}

// ── Page setup ──

const A3: &str = "ISO_A3_(297.00_x_420.00_MM)";

/// Sets the paper in the page setup window of the open layout.
fn set_sheet(app: &mut OpenCADStudio, paper: &str) {
    let _ = app.update_root(Message::Plot(PlotMsg::DialogOpen));
    set_sheet_in_window(app, paper);
    dialog(app, PlotDlgMsg::Close);
}

fn set_sheet_in_window(app: &mut OpenCADStudio, paper: &str) {
    dialog(app, PlotDlgMsg::Paper(paper.into()));
    dialog(app, PlotDlgMsg::Orientation("Landscape".into()));
    dialog(app, PlotDlgMsg::SetCurrent);
}

/// The paper's width and height as stored, and the sheet's limits.
type Sheet = ((f64, f64), ((f64, f64), (f64, f64)));

fn sheet(app: &OpenCADStudio, name: &str) -> Sheet {
    let scene = &app.tabs[app.active_tab].scene;
    let setup = scene.session.plot_settings_for(name).unwrap();
    let limits = scene
        .session
        .document
        .objects
        .values()
        .find_map(|object| match object {
            document::objects::ObjectType::Layout(layout) if layout.name == name => {
                Some((layout.min_limits, layout.max_limits))
            }
            _ => None,
        });
    ((setup.paper_width, setup.paper_height), limits.unwrap())
}

fn page_setup_for(app: &mut OpenCADStudio, clicked: &str, all: &[&str]) {
    send(
        app,
        LayoutMsg::PageSetupMany {
            clicked: clicked.into(),
            all: names(all),
        },
    );
}

#[test]
fn a_page_setup_goes_to_all_the_selected() {
    let mut app = with_layouts(&["A", "B", "C"]);
    click(&mut app, "A");
    app.tabs[app.active_tab].history.end_command_run();
    let before = ["A", "B", "C"].map(|name| sheet(&app, name));

    page_setup_for(&mut app, "A", &["A", "B"]);
    assert!(app.dialog_open(ModalKind::Plot));
    assert_eq!(app.page_setup_layouts(), ["A", "B"]);
    set_sheet_in_window(&mut app, A3);
    app.tabs[app.active_tab].history.end_command_run();
    assert_eq!(sheet(&app, "A").0, (297.0, 420.0));
    assert_eq!(sheet(&app, "B"), sheet(&app, "A"), "paper and limits");
    assert_eq!(sheet(&app, "C"), before[2]);

    app.undo_steps(1);
    assert_eq!(["A", "B", "C"].map(|name| sheet(&app, name)), before);
    let kept = ["Model", "A", "B", "C"];
    assert_eq!(layouts(&app), kept, "no more than the page setup is undone");
}

/// B was never opened: its first visit must not put the default sheet back.
#[test]
fn a_page_setup_stays_when_its_layout_opens() {
    let mut app = with_layouts(&["A", "B"]);
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .layout_setup
        .unopened_layouts
        .insert("B".into());
    page_setup_for(&mut app, "A", &["A", "B"]);
    set_sheet_in_window(&mut app, A3);
    dialog(&mut app, PlotDlgMsg::Close);
    let set = sheet(&app, "B");
    assert_eq!(set.0, (297.0, 420.0));
    send(&mut app, LayoutMsg::Switch("B".into()));
    assert_eq!(sheet(&app, "B"), set);
    assert!(app.tabs[i].scene.viewport_count() > 0);
}

#[test]
fn the_page_setup_window_opened_again_is_for_one_layout() {
    let mut app = with_layouts(&["A", "B"]);
    page_setup_for(&mut app, "A", &["A", "B"]);
    dialog(&mut app, PlotDlgMsg::Close);
    let before = sheet(&app, "B");
    let _ = app.update_root(Message::Plot(PlotMsg::DialogOpen));
    assert!(app.page_setup_layouts().is_empty());
    set_sheet_in_window(&mut app, A3);
    assert_eq!(sheet(&app, "A").0, (297.0, 420.0));
    assert_eq!(sheet(&app, "B"), before);
}

/// The window stays open beside the drawing: once another layout is open,
/// it is for that one.
#[test]
fn a_layout_opened_meanwhile_gets_the_page_setup_alone() {
    let mut app = with_layouts(&["A", "B", "C"]);
    page_setup_for(&mut app, "A", &["A", "B"]);
    let before = sheet(&app, "B");
    send(&mut app, LayoutMsg::Switch("C".into()));
    assert!(app.page_setup_layouts().is_empty());
    set_sheet_in_window(&mut app, A3);
    assert_eq!(sheet(&app, "C").0, (297.0, 420.0));
    assert_eq!(sheet(&app, "B"), before);
}

/// Picking the plot window closes the page setup window and opens it again.
#[test]
fn a_picked_plot_window_keeps_the_layouts() {
    let mut app = with_layouts(&["A", "B"]);
    page_setup_for(&mut app, "A", &["A", "B"]);
    dialog(&mut app, PlotDlgMsg::PickWindow);
    assert!(app.active_modal.is_none());
    let _ = app.run_command_line("PLOTWINDOW 10,10 90,60");
    assert!(app.dialog_open(ModalKind::Plot));
    assert_eq!(app.page_setup_layouts(), ["A", "B"]);
}

/// PLOTWINDOW opens the window without the menu, so a set left from before
/// would be written to without a word.
#[test]
fn a_closed_page_setup_window_forgets_its_layouts() {
    let mut app = with_layouts(&["A", "B"]);
    page_setup_for(&mut app, "A", &["A", "B"]);
    dialog(&mut app, PlotDlgMsg::Close);
    let before = sheet(&app, "B");
    pick_window(&mut app);
    assert!(app.dialog_open(ModalKind::Plot));
    assert!(app.page_setup_layouts().is_empty());
    set_sheet_in_window(&mut app, A3);
    assert_eq!(sheet(&app, "B"), before);
}

#[test]
fn a_cancelled_window_pick_forgets_the_layouts() {
    let mut app = with_layouts(&["A", "B"]);
    page_setup_for(&mut app, "A", &["A", "B"]);
    dialog(&mut app, PlotDlgMsg::PickWindow);
    let _ = app.update_root(Message::Command("PLOTWINDOW".into()));
    let _ = app.update_root(Message::CommandLine(CommandLineMsg::Escape));
    assert!(!app.dialog_open(ModalKind::Plot));
    pick_window(&mut app);
    assert!(app.page_setup_layouts().is_empty());
}

fn pick_window(app: &mut OpenCADStudio) {
    let _ = app.run_command_line("PLOTWINDOW 10,10 90,60");
}
