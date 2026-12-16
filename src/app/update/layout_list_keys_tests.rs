//! Up and Down in the lists of the Layer States Manager, the Layout Manager
//! and the Rename dialog after a click in them.

use iced::Task;

use crate::app::{ArrowKey, Message, ModalKind, OpenCADStudio};
use crate::ui::list_keys::ListView;
use crate::ui::modal::ModalSizing;
use crate::ui::window::layer_state_manager::{self, LayerStateMsg};
use crate::ui::window::layout_manager::{self, LayoutManagerMsg};
use crate::ui::window::rename::{self, RenameMsg, KINDS};

use ArrowKey::{Down, Up};

fn new_drawing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

fn press(app: &mut OpenCADStudio, direction: ArrowKey) -> Task<Message> {
    app.update(Message::ArrowKeyPressed {
        direction,
        shortcut: String::new(),
        extend_selection: false,
    })
}

/// A list of `rows` rows of 20 that shows its first two.
fn two_rows_of(rows: usize) -> ListView {
    ListView {
        offset: 0.0,
        height: 40.0,
        content: 20.0 * rows as f32,
    }
}

/// What a click on the row that shows `label` sends.
fn click_on(view: iced::Element<'_, Message>, label: &str) -> Vec<Message> {
    let mut ui = iced_test::simulator(view);
    ui.click(label).expect("the row is on screen");
    ui.into_messages().collect()
}

// ── Layer States Manager ──

/// The manager open on the states `Alpha`, `Beta`, `Gamma` and `Delta`, in
/// the order the list shows them.
fn with_layer_states() -> (OpenCADStudio, Vec<String>) {
    let mut app = new_drawing();
    for name in ["Alpha", "Beta", "Gamma", "Delta"] {
        let _ = app.dispatch_command(&format!("LAYERSTATE SAVE {name}"));
    }
    let _ = app.update(Message::LayerState(LayerStateMsg::ManagerOpen));
    assert_eq!(app.active_modal, Some(ModalKind::LayerStateManager));
    let rows = app.layer_state_rows();
    assert_eq!(rows.len(), 4);
    (app, rows)
}

fn click_state(app: &mut OpenCADStudio, name: &str) {
    let _ = app.update(Message::LayerState(LayerStateMsg::ManagerSelect(
        name.to_string(),
    )));
}

fn state(app: &OpenCADStudio) -> Option<&str> {
    app.layer_manager.layer_state.selected.as_deref()
}

#[test]
fn layer_states_step_in_the_order_shown_and_stop_at_the_ends() {
    let (mut app, rows) = with_layer_states();
    click_state(&mut app, &rows[0]);
    for row in [1, 2, 3, 3] {
        let _ = press(&mut app, Down);
        assert_eq!(state(&app), Some(rows[row].as_str()));
        assert_eq!(
            app.layer_manager.layer_state.name_buf, rows[row],
            "the fields follow, as after a click"
        );
    }
    for row in [2, 1, 0, 0] {
        let _ = press(&mut app, Up);
        assert_eq!(state(&app), Some(rows[row].as_str()));
    }
}

#[test]
fn layer_states_step_only_through_the_states_the_search_shows() {
    let (mut app, _) = with_layer_states();
    let _ = app.update(Message::LayerState(LayerStateMsg::ManagerFilter(
        " L ".into(),
    )));
    let shown = app.layer_state_rows();
    assert_eq!(shown.len(), 2, "Alpha and Delta: {shown:?}");
    click_state(&mut app, &shown[0]);
    let _ = press(&mut app, Down);
    assert_eq!(state(&app), Some(shown[1].as_str()));
    let _ = press(&mut app, Down);
    assert_eq!(state(&app), Some(shown[1].as_str()), "the last one shown");
}

#[test]
fn layer_states_need_a_click_in_the_list_and_typing_takes_the_keys_back() {
    let (mut app, rows) = with_layer_states();
    let opened_on = state(&app).map(str::to_string);
    let _ = press(&mut app, Down);
    let _ = press(&mut app, Up);
    assert_eq!(state(&app).map(str::to_string), opened_on, "no click yet");
    let typed: [fn(String) -> LayerStateMsg; 3] = [
        LayerStateMsg::ManagerName,
        LayerStateMsg::ManagerDescription,
        LayerStateMsg::ManagerFilter,
    ];
    for field in typed {
        click_state(&mut app, &rows[0]);
        let _ = app.update(Message::LayerState(field("a".into())));
        let _ = press(&mut app, Down);
        assert_eq!(state(&app), Some(rows[0].as_str()));
    }
    click_state(&mut app, &rows[0]);
    let _ = app.update(Message::LayerState(LayerStateMsg::ManagerOpen));
    assert!(
        !app.layer_manager.layer_state.list_keys.active,
        "off again when the dialog opens"
    );
}

#[test]
fn layer_states_scroll_to_the_reached_row() {
    let (mut app, rows) = with_layer_states();
    click_state(&mut app, &rows[0]);
    let view = LayerStateMsg::ManagerListScrolled(two_rows_of(4));
    let _ = app.update(Message::LayerState(view));
    let offset = |app: &OpenCADStudio| app.layer_manager.layer_state.list_keys.view.unwrap().offset;
    assert_eq!(
        press(&mut app, Down).units(),
        0,
        "the second row is in view"
    );
    assert_eq!(press(&mut app, Down).units(), 1, "the third row is not");
    assert!(offset(&app) > 0.0);
    // Two states left: they fit, so the list does not report its scroll.
    let before = offset(&app);
    let _ = app.update(Message::LayerState(LayerStateMsg::ManagerFilter(
        "l".into(),
    )));
    let shown = app.layer_state_rows();
    click_state(&mut app, &shown[0]);
    assert_eq!(press(&mut app, Down).units(), 0);
    assert_eq!(offset(&app), before, "the view of the longer list stays");
}

#[test]
fn a_click_on_a_layer_state_turns_the_keys_on() {
    let (mut app, rows) = with_layer_states();
    let states = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .layer_states();
    let messages = click_on(
        layer_state_manager::view_window(states, None, "", "", "", ModalSizing::FILL),
        &rows[1],
    );
    for message in messages {
        let _ = app.update(message);
    }
    let _ = press(&mut app, Down);
    assert_eq!(state(&app), Some(rows[2].as_str()));
}

// ── Layout Manager ──

/// The manager open on Model and at least three paper layouts.
fn with_layouts() -> (OpenCADStudio, Vec<String>) {
    let mut app = new_drawing();
    let _ = app.update(Message::LayoutManager(LayoutManagerMsg::Open));
    assert_eq!(app.active_modal, Some(ModalKind::LayoutManager));
    while app.tabs[app.active_tab].scene.layout_names().len() < 4 {
        let _ = app.update(Message::LayoutManager(LayoutManagerMsg::New));
    }
    let _ = app.update(Message::LayoutManager(LayoutManagerMsg::Open));
    let rows = app.tabs[app.active_tab].scene.layout_names();
    assert_eq!(rows.len(), 4);
    (app, rows)
}

fn click_layout(app: &mut OpenCADStudio, name: &str) {
    let _ = app.update(Message::LayoutManager(LayoutManagerMsg::Select(
        name.to_string(),
    )));
}

fn layout(app: &OpenCADStudio) -> &str {
    &app.layout_ui.layout_manager_selected
}

#[test]
fn layouts_step_and_stop_at_the_ends_with_the_rename_field() {
    let (mut app, rows) = with_layouts();
    let current = app.tabs[app.active_tab]
        .scene
        .session
        .current_layout
        .clone();
    click_layout(&mut app, "Model");
    for row in [1, 2, 3, 3] {
        let _ = press(&mut app, Down);
        assert_eq!(layout(&app), rows[row]);
        assert_eq!(app.layout_ui.layout_manager_rename_buf, rows[row]);
    }
    for row in [2, 1, 0, 0] {
        let _ = press(&mut app, Up);
        assert_eq!(layout(&app), rows[row]);
    }
    assert_eq!(
        app.layout_ui.layout_manager_rename_buf, "",
        "Model cannot be renamed"
    );
    assert_eq!(
        app.tabs[app.active_tab].scene.session.current_layout, current,
        "a step selects only: the drawing stays on its layout"
    );
}

#[test]
fn layouts_step_in_the_order_the_tabs_have_now() {
    let (mut app, rows) = with_layouts();
    click_layout(&mut app, &rows[3]);
    let _ = app.update(Message::LayoutManager(LayoutManagerMsg::MoveLeft));
    let _ = press(&mut app, Down);
    assert_eq!(layout(&app), rows[2], "the one it changed places with");
}

#[test]
fn layouts_need_a_click_in_the_list_and_typing_takes_the_keys_back() {
    let (mut app, rows) = with_layouts();
    let _ = press(&mut app, Down);
    assert_eq!(layout(&app), "Model", "no click yet");
    click_layout(&mut app, &rows[1]);
    let _ = app.update(Message::LayoutManager(LayoutManagerMsg::RenameBuf(
        "Plan".into(),
    )));
    let _ = press(&mut app, Down);
    assert_eq!(layout(&app), rows[1]);
    assert_eq!(app.layout_ui.layout_manager_rename_buf, "Plan");
    click_layout(&mut app, &rows[1]);
    let _ = app.update(Message::LayoutManager(LayoutManagerMsg::Open));
    assert!(
        !app.layout_ui.layout_manager_keys.active,
        "off again when the dialog opens"
    );
}

#[test]
fn layouts_scroll_to_the_reached_row() {
    let (mut app, _) = with_layouts();
    click_layout(&mut app, "Model");
    let view = LayoutManagerMsg::ListScrolled(two_rows_of(4));
    let _ = app.update(Message::LayoutManager(view));
    assert_eq!(
        press(&mut app, Down).units(),
        0,
        "the second row is in view"
    );
    assert_eq!(press(&mut app, Down).units(), 1, "the third row is not");
    assert!(app.layout_ui.layout_manager_keys.view.unwrap().offset > 0.0);
}

#[test]
fn a_click_on_a_layout_turns_the_keys_on() {
    let (mut app, rows) = with_layouts();
    let messages = click_on(
        layout_manager::view_window(rows.clone(), "Model", "", "Model".into(), ModalSizing::FILL),
        &rows[1],
    );
    for message in messages {
        let _ = app.update(message);
    }
    let _ = press(&mut app, Down);
    assert_eq!(layout(&app), rows[2]);
}

// ── Rename ──

/// The dialog open on the layers `A`, `B`, `C` and `D`.
fn with_rename() -> OpenCADStudio {
    let mut app = new_drawing();
    for name in ["C", "A", "D", "B"] {
        let layer = document::tables::Layer::new(name);
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .layers
            .add(layer)
            .unwrap();
    }
    app.open_rename_dialog();
    assert_eq!(rename_state(&app).items, ["A", "B", "C", "D"]);
    app
}

fn rename_state(app: &OpenCADStudio) -> &rename::State {
    app.dialogs.rename_dialog.as_ref().unwrap()
}

fn rename_msg(app: &mut OpenCADStudio, msg: RenameMsg) {
    let _ = app.update(Message::Rename(msg));
}

fn item(app: &OpenCADStudio) -> Option<&str> {
    rename_state(app).item.as_deref()
}

#[test]
fn rename_items_step_and_stop_at_the_ends() {
    let mut app = with_rename();
    let kind = rename_state(&app).kind;
    rename_msg(&mut app, RenameMsg::Item("A".into()));
    for name in ["B", "C", "D", "D"] {
        let _ = press(&mut app, Down);
        assert_eq!(item(&app), Some(name));
    }
    for name in ["C", "B", "A", "A"] {
        let _ = press(&mut app, Up);
        assert_eq!(item(&app), Some(name));
    }
    assert_eq!(rename_state(&app).kind, kind, "the kinds do not move");
}

#[test]
fn rename_kinds_step_with_their_items_and_stop_at_the_ends() {
    let mut app = with_rename();
    rename_msg(&mut app, RenameMsg::Item("B".into()));
    rename_msg(&mut app, RenameMsg::Kind(1));
    let _ = press(&mut app, Down);
    let layers = KINDS.iter().position(|kind| *kind == "LAYER").unwrap();
    assert_eq!(rename_state(&app).kind, layers, "the list clicked last");
    assert_eq!(rename_state(&app).items, ["A", "B", "C", "D"]);
    assert_eq!(item(&app), None);
    for _ in 0..KINDS.len() {
        let _ = press(&mut app, Down);
    }
    assert_eq!(rename_state(&app).kind, KINDS.len() - 1);
    for _ in 0..KINDS.len() {
        let _ = press(&mut app, Up);
    }
    assert_eq!(rename_state(&app).kind, 0);
}

#[test]
fn rename_needs_a_click_in_a_list_and_typing_takes_the_keys_back() {
    let mut app = with_rename();
    let kind = rename_state(&app).kind;
    let _ = press(&mut app, Down);
    assert_eq!(item(&app), None, "no click yet");
    assert_eq!(rename_state(&app).kind, kind);
    rename_msg(&mut app, RenameMsg::Item("A".into()));
    rename_msg(&mut app, RenameMsg::NewName("x".into()));
    let _ = press(&mut app, Down);
    assert_eq!(item(&app), Some("A"));
    rename_msg(&mut app, RenameMsg::Kind(kind));
    rename_msg(&mut app, RenameMsg::NewName("x".into()));
    let _ = press(&mut app, Down);
    assert_eq!(rename_state(&app).kind, kind);
}

#[test]
fn rename_lists_scroll_each_to_its_own_row() {
    let mut app = with_rename();
    rename_msg(
        &mut app,
        RenameMsg::KindListScrolled(two_rows_of(KINDS.len())),
    );
    rename_msg(&mut app, RenameMsg::ItemListScrolled(two_rows_of(4)));
    let offsets = |app: &OpenCADStudio| {
        let state = rename_state(app);
        (
            state.kind_keys.view.unwrap().offset,
            state.item_keys.view.unwrap().offset,
        )
    };
    rename_msg(&mut app, RenameMsg::Item("A".into()));
    assert_eq!(
        press(&mut app, Down).units(),
        0,
        "the second row is in view"
    );
    assert_eq!(press(&mut app, Down).units(), 1, "the third row is not");
    let (kinds, items) = offsets(&app);
    assert_eq!(kinds, 0.0);
    assert!(items > 0.0);
    rename_msg(&mut app, RenameMsg::Kind(0));
    let _ = press(&mut app, Down);
    let _ = press(&mut app, Down);
    let (kinds, after) = offsets(&app);
    assert!(kinds > 0.0);
    assert_eq!(after, items);
}

/// A kind whose items fit does not report its scroll: the view is still that
/// of the longer list.
#[test]
fn rename_does_not_scroll_by_the_view_of_another_kind() {
    let mut app = with_rename();
    rename_msg(&mut app, RenameMsg::ItemListScrolled(two_rows_of(4)));
    let layer = document::tables::Layer::new("E");
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .layers
        .add(layer)
        .unwrap();
    let layers = rename_state(&app).kind;
    rename_msg(&mut app, RenameMsg::Kind(layers));
    rename_msg(&mut app, RenameMsg::Item("D".into()));
    assert_eq!(press(&mut app, Down).units(), 0);
    assert_eq!(item(&app), Some("E"));
    assert_eq!(rename_state(&app).item_keys.view.unwrap().offset, 0.0);
}

#[test]
fn a_click_on_a_rename_item_turns_the_keys_on() {
    let mut app = with_rename();
    let messages = click_on(rename::view(rename_state(&app), ModalSizing::FILL), "B");
    for message in messages {
        let _ = app.update(message);
    }
    let _ = press(&mut app, Down);
    assert_eq!(item(&app), Some("C"));
}
