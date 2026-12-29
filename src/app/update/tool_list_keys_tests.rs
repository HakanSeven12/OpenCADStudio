//! Up and Down in the lists of Find and Replace, the Plugin Manager, Point
//! Group Properties, Customize User Interface, Check Spelling and the
//! surface list, after a click in the list.

use crate::app::{ArrowKey, Message, ModalKind, OpenCADStudio};
use crate::ui::list_keys::ListKeys;
use crate::ui::window::find_replace::{self, FindMsg, FindNotice, FindScope};
use crate::ui::window::point_group::{self, ListCol, PgTab, PointGroupMsg, PointGroupWindow};
use crate::ui::window::ribbon_customize::{self, Doomed, List, Msg as CustomizeMsg};
use crate::ui::window::shortcuts::{ShortcutField, ShortcutMsg};
use crate::ui::window::spell_dialog::{self, SpellMsg, SpellState};
use crate::ui::window::surface_list::{SurfaceList, SurfaceListMsg};
use crate::ui::window::user_command_editor as own;

fn press(app: &mut OpenCADStudio, direction: ArrowKey) {
    let _ = app.update(Message::ArrowKeyPressed {
        direction,
        shortcut: String::new(),
        extend_selection: false,
    });
}

fn down(app: &mut OpenCADStudio) {
    press(app, ArrowKey::Down);
}

fn up(app: &mut OpenCADStudio) {
    press(app, ArrowKey::Up);
}

/// One frame of the window; `act` gets it, and the application gets what the
/// widgets sent.
fn frame(
    app: &mut OpenCADStudio,
    act: impl FnOnce(&mut iced_test::simulator::Simulator<'_, Message>),
) {
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(1280.0, 900.0),
        app.view_main(),
    );
    ui.simulate([iced::Event::Window(iced::window::Event::RedrawRequested(
        iced::time::Instant::now(),
    ))]);
    act(&mut ui);
    let messages: Vec<_> = ui.into_messages().collect();
    for message in messages {
        let _ = app.update(message);
    }
}

/// A click on the row that shows `label`.
fn click(app: &mut OpenCADStudio, label: &str) {
    frame(app, |ui| {
        ui.click(label).unwrap_or_else(|e| panic!("{label}: {e:?}"));
    });
}

/// The drawn list `id` tells where it is scrolled; keys past its end then
/// scroll it to its last row, and back to the first.
fn assert_scrolls(
    app: &mut OpenCADStudio,
    id: iced::widget::Id,
    keys: impl Fn(&OpenCADStudio) -> ListKeys,
) {
    frame(app, |ui| {
        ui.find(id).expect("the list has its id");
    });
    let view = keys(app).view.expect("the list tells where it is scrolled");
    assert_eq!(view.offset, 0.0);
    assert!(view.content > view.height + 1.0, "{view:?} does not scroll");
    for _ in 0..200 {
        down(app);
    }
    let offset = keys(app).view.unwrap().offset;
    let end = view.content - view.height;
    assert!((offset - end).abs() < 1.5, "{offset} is not the end {end}");
    for _ in 0..200 {
        up(app);
    }
    let offset = keys(app).view.unwrap().offset;
    assert!(offset < 30.0, "the first row shows: {offset}");
}

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

// ── Check Spelling ──

fn spell_app(words: &[&str]) -> OpenCADStudio {
    let mut app = new_app();
    app.spell = Some(SpellState {
        suggestions: words.iter().map(|w| w.to_string()).collect(),
        replacement: words[0].to_string(),
        current: Some(spell_dialog::SpellFind {
            handle: document::Handle::new(1),
            word: "wrod".into(),
            start: 0,
            end: 4,
            text: "wrod".into(),
        }),
        ..SpellState::default()
    });
    app.active_modal = Some(ModalKind::Spell);
    app
}

fn replacement(app: &OpenCADStudio) -> &str {
    &app.spell.as_ref().unwrap().replacement
}

#[test]
fn the_arrows_step_through_the_spelling_suggestions() {
    let mut app = spell_app(&["wordalpha", "wordbeta", "wordgamma"]);
    down(&mut app);
    assert_eq!(replacement(&app), "wordalpha", "no click in the list yet");
    click(&mut app, "wordbeta");
    assert_eq!(replacement(&app), "wordbeta");
    down(&mut app);
    assert_eq!(replacement(&app), "wordgamma", "the replacement follows");
    down(&mut app);
    assert_eq!(replacement(&app), "wordgamma", "the last word: Down stops");
    for _ in 0..4 {
        up(&mut app);
    }
    assert_eq!(replacement(&app), "wordalpha", "the first word: Up stops");
    let _ = app.update(Message::Spell(SpellMsg::Replacement("wordbeta".into())));
    down(&mut app);
    assert_eq!(replacement(&app), "wordbeta", "typed: not the list's key");
}

#[test]
fn the_spelling_suggestions_scroll_to_the_reached_word() {
    let words: Vec<String> = (0..30).map(|n| format!("word{n}")).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let mut app = spell_app(&words);
    let _ = app.update(Message::Spell(SpellMsg::Suggestion("word0".into())));
    assert_scrolls(&mut app, spell_dialog::list_id(), |app| {
        app.spell.as_ref().unwrap().list_keys
    });
}

// ── Find and Replace ──

/// `count` texts `note 1`, `note 2`, ... listed as results.
fn find_app(count: usize) -> OpenCADStudio {
    let mut app = new_app();
    for n in 1..=count {
        let mut text = document::entities::Text::new();
        text.value = format!("note {n}");
        text.height = 2.5;
        text.insertion_point = document::types::Vector3::new(100.0 * n as f64, 0.0, 0.0);
        app.tabs[app.active_tab]
            .scene
            .add_entity(document::EntityType::Text(Box::new(text)));
    }
    let _ = app.open_find_replace();
    app.dialogs.find_replace.scope = FindScope::Space;
    for msg in [
        FindMsg::ListResults(true),
        FindMsg::Search("note".into()),
        FindMsg::Find,
        FindMsg::Dismiss,
    ] {
        let _ = app.update(Message::Find(msg));
    }
    assert_eq!(app.dialogs.find_replace.results.len(), count);
    app
}

#[test]
fn find_lists_every_match_and_steps_down_the_list() {
    let mut app = find_app(3);
    for msg in [
        FindMsg::ListResults(false),
        FindMsg::Search("note".into()),
        FindMsg::Find,
    ] {
        let _ = app.update(Message::Find(msg));
    }
    assert_eq!(app.dialogs.find_replace.results.len(), 3);
    assert_eq!(found(&app), ["note 1"]);
    let _ = app.update(Message::Find(FindMsg::Find));
    assert_eq!(found(&app), ["note 2"]);
    // On from the row clicked; past the last one the search ends.
    let _ = app.update(row(2, false, false));
    let _ = app.update(Message::Find(FindMsg::Find));
    assert!(app.dialogs.find_replace.notice.is_some());
    assert!(found(&app).is_empty());
}

/// The text of each highlighted result.
fn found(app: &OpenCADStudio) -> Vec<&str> {
    let state = &app.dialogs.find_replace;
    state
        .results
        .iter()
        .filter(|r| state.highlighted.contains(&r.key))
        .map(|r| r.text.as_str())
        .collect()
}

fn row(n: usize, ctrl: bool, shift: bool) -> Message {
    Message::Find(FindMsg::Row(n, Some((ctrl, shift))))
}

fn view_target(app: &OpenCADStudio) -> glam::DVec3 {
    let scene = &app.tabs[app.active_tab].scene;
    let target = scene.view_state.camera.borrow().target;
    target
}

#[test]
fn the_arrows_step_through_the_find_results_and_show_each_one() {
    let mut app = find_app(3);
    down(&mut app);
    assert_eq!(found(&app), ["note 1"], "no click in the list yet");
    let _ = app.update(row(1, false, false));
    let second = view_target(&app);
    let _ = app.update(row(0, false, false));
    assert_ne!(view_target(&app), second);
    down(&mut app);
    assert_eq!(found(&app), ["note 2"]);
    assert_eq!(view_target(&app), second, "the drawing shows the result");
    let key = app.dialogs.find_replace.results[1].key;
    assert_eq!(
        app.dialogs.find_replace.current_match,
        Some(key),
        "Replace acts on it"
    );
    down(&mut app);
    down(&mut app);
    assert_eq!(found(&app), ["note 3"], "the last result: Down stops");
    for _ in 0..4 {
        up(&mut app);
    }
    assert_eq!(found(&app), ["note 1"], "the first result: Up stops");
}

#[test]
fn an_arrow_leaves_one_find_result_highlighted_whatever_key_is_held() {
    let mut app = find_app(3);
    let _ = app.update(row(0, false, false));
    let _ = app.update(row(1, false, true));
    assert_eq!(found(&app), ["note 1", "note 2"]);
    app.keys.ctrl_down = true;
    down(&mut app);
    assert_eq!(
        found(&app),
        ["note 3"],
        "one step from the row clicked last"
    );
}

#[test]
fn typing_a_replacement_or_an_open_card_holds_the_find_results() {
    let mut app = find_app(3);
    let _ = app.update(row(0, false, false));
    app.dialogs.find_replace.notice = Some(FindNotice::CannotSelect);
    down(&mut app);
    assert_eq!(found(&app), ["note 1"], "the card waits for its OK");
    let _ = app.update(Message::Find(FindMsg::Dismiss));
    down(&mut app);
    assert_eq!(found(&app), ["note 2"]);
    let _ = app.update(Message::Find(FindMsg::Replacement("x".into())));
    down(&mut app);
    assert_eq!(found(&app), ["note 2"]);
    let _ = app.update(row(0, false, false));
    let _ = app.open_find_replace();
    assert!(
        !app.dialogs.find_replace.list_keys.active,
        "a new opening starts without the keys"
    );
}

#[test]
fn the_find_results_scroll_to_the_reached_row() {
    let mut app = find_app(30);
    let _ = app.update(row(0, false, false));
    assert_scrolls(&mut app, find_replace::list_id(), |app| {
        app.dialogs.find_replace.list_keys
    });
}

// ── The surface list ──

#[test]
fn the_arrows_step_through_the_surface_list() {
    let mut app = new_app();
    app.surface_list = Some(SurfaceList {
        names: vec!["Ground".into(), "Design".into(), "Rock".into()],
        picked: 0,
        clouds: None,
        list_keys: ListKeys::default(),
    });
    app.active_modal = Some(ModalKind::SurfaceList);
    let picked = |app: &OpenCADStudio| app.surface_list.as_ref().unwrap().picked;
    down(&mut app);
    assert_eq!(picked(&app), 0, "no click in the list yet");
    click(&mut app, "Design");
    assert_eq!(picked(&app), 1);
    down(&mut app);
    down(&mut app);
    assert_eq!(picked(&app), 2, "the last surface: Down stops");
    for _ in 0..4 {
        up(&mut app);
    }
    assert_eq!(picked(&app), 0, "the first surface: Up stops");
    let _ = app.update(Message::SurfaceList(SurfaceListMsg::Pick(2)));
    up(&mut app);
    assert_eq!(picked(&app), 1);
}

// ── Point Group Properties ──

fn point(number: u32, name: &str, easting: f64) -> crate::modules::civil::point_group_query::Point {
    crate::modules::civil::point_group_query::Point {
        number,
        position: [easting, 0.0, 0.0],
        name: Some(name.into()),
        raw: None,
        format: None,
        full: None,
        geo: None,
        style: String::new(),
        label: String::new(),
        layer: String::new(),
        overrides: Default::default(),
    }
}

/// The window of a new group with every one of `points`, on `tab`.
fn point_group_app(
    points: Vec<crate::modules::civil::point_group_query::Point>,
    tab: PgTab,
) -> OpenCADStudio {
    let mut app = new_app();
    app.open_point_group_window(None);
    group(&mut app).points = points;
    for msg in [PointGroupMsg::IncludeAll(true), PointGroupMsg::Tab(tab)] {
        let _ = app.update(Message::PointGroup(msg));
    }
    app
}

fn group(app: &mut OpenCADStudio) -> &mut PointGroupWindow {
    app.point_ui.point_tools.point_group.as_mut().unwrap()
}

#[test]
fn the_arrows_step_through_the_point_list_as_sorted_and_filtered() {
    let points = vec![
        point(1, "oak", 30.0),
        point(2, "elm", 10.0),
        point(3, "oak", 20.0),
        point(4, "oak", 40.0),
    ];
    let mut app = point_group_app(points, PgTab::PointList);
    let picked = |app: &mut OpenCADStudio| group(app).list.picked;
    down(&mut app);
    assert_eq!(picked(&mut app), None, "no click in the list yet");
    let _ = app.update(Message::PointGroup(PointGroupMsg::ListSort(
        ListCol::Easting,
    )));
    // By easting: 2, 3, 1, 4.
    click(&mut app, "elm");
    assert_eq!(picked(&mut app), Some(2));
    down(&mut app);
    assert_eq!(picked(&mut app), Some(3));
    for _ in 0..4 {
        down(&mut app);
    }
    assert_eq!(picked(&mut app), Some(4), "the last point: Down stops");
    let _ = app.update(Message::PointGroup(PointGroupMsg::ListFilter("oak".into())));
    up(&mut app);
    assert_eq!(picked(&mut app), Some(4), "typed: not the list's key");
    let _ = app.update(Message::PointGroup(PointGroupMsg::ListPick(4)));
    for _ in 0..4 {
        up(&mut app);
    }
    assert_eq!(picked(&mut app), Some(3), "the filter hides the elm");
    let _ = app.update(Message::PointGroup(PointGroupMsg::Tab(PgTab::Summary)));
    let _ = app.update(Message::PointGroup(PointGroupMsg::Tab(PgTab::PointList)));
    down(&mut app);
    assert_eq!(picked(&mut app), Some(3), "another tab gives the keys back");
}

#[test]
fn the_point_list_scrolls_to_the_reached_point() {
    let points = (1..=60).map(|n| point(n, "p", n as f64)).collect();
    let mut app = point_group_app(points, PgTab::PointList);
    let _ = app.update(Message::PointGroup(PointGroupMsg::ListPick(1)));
    assert_scrolls(&mut app, point_group::point_list_id(), |app| {
        let window = app.point_ui.point_tools.point_group.as_ref().unwrap();
        window.list.list_keys
    });
}

/// The window on Query Builder with `rows` new rows.
fn query_app(rows: usize) -> OpenCADStudio {
    let mut app = point_group_app(Vec::new(), PgTab::QueryBuilder);
    let window = group(&mut app);
    window.modify_query = true;
    window.rows = vec![Default::default(); rows];
    app
}

#[test]
fn the_arrows_step_through_the_query_rows() {
    let mut app = query_app(3);
    let row = |app: &mut OpenCADStudio| group(app).row;
    let pg = Message::PointGroup;
    down(&mut app);
    assert_eq!(row(&mut app), None, "no click in the rows yet");
    let _ = app.update(pg(PointGroupMsg::SelectRow(0)));
    for _ in 0..4 {
        down(&mut app);
    }
    assert_eq!(row(&mut app), Some(2), "the last row: Down stops");
    up(&mut app);
    assert_eq!(row(&mut app), Some(1));
    let _ = app.update(pg(PointGroupMsg::RowValue(1, "oak".into())));
    up(&mut app);
    assert_eq!(row(&mut app), Some(1), "typed: not the list's key");
    let _ = app.update(pg(PointGroupMsg::SelectRow(1)));
    group(&mut app).locked = true;
    up(&mut app);
    assert_eq!(row(&mut app), Some(1), "a locked group takes no click");
}

#[test]
fn the_query_rows_scroll_to_the_reached_row() {
    let mut app = query_app(30);
    let _ = app.update(Message::PointGroup(PointGroupMsg::SelectRow(0)));
    assert_scrolls(&mut app, point_group::rows_id(), |app| {
        let window = app.point_ui.point_tools.point_group.as_ref().unwrap();
        window.row_keys
    });
}

#[test]
fn a_scrolled_point_list_keeps_the_error_on_show() {
    let mut app = point_group_app(Vec::new(), PgTab::PointList);
    group(&mut app).error = Some("Point list is not valid!".into());
    let view = crate::ui::list_keys::ListView {
        offset: 0.0,
        height: 40.0,
        content: 80.0,
    };
    for msg in [
        PointGroupMsg::ListScrolled(view),
        PointGroupMsg::RowsScrolled(view),
    ] {
        let _ = app.update(Message::PointGroup(msg));
    }
    assert!(group(&mut app).error.is_some());
}

// ── Customize User Interface ──

fn customize(app: &mut OpenCADStudio, msg: CustomizeMsg) {
    let _ = app.update(Message::RibbonCustomize(msg));
}

fn window(app: &OpenCADStudio) -> &ribbon_customize::State {
    app.menus.ribbon_customize.as_ref().unwrap()
}

/// The window with `count` panels `Panel 0`, ..., each with the commands
/// LINE, CIRCLE and ARC.
fn customize_app(count: usize) -> OpenCADStudio {
    let mut app = new_app();
    app.ribbon.set_custom_panels(
        (0..count)
            .map(|n| crate::ui::ribbon::CustomPanel {
                title: format!("Panel {n}"),
                commands: ["LINE", "CIRCLE", "ARC"].map(String::from).to_vec(),
            })
            .collect(),
    );
    let _ = app.update(Message::Ribbon(crate::ui::ribbon::RibbonMsg::CustomizeOpen));
    customize(&mut app, CustomizeMsg::Own(own::Msg::Show(false)));
    app
}

#[test]
fn the_arrows_step_through_the_panels_and_a_panels_commands() {
    let mut app = customize_app(3);
    down(&mut app);
    assert_eq!(window(&app).selected, Some(0), "no click in the list yet");
    click(&mut app, "Panel 1");
    assert_eq!(window(&app).selected, Some(1));
    for _ in 0..3 {
        down(&mut app);
    }
    assert_eq!(window(&app).selected, Some(2), "the last panel: Down stops");

    // A click in the commands moves the keys there.
    customize(&mut app, CustomizeMsg::SelectCommand(1));
    down(&mut app);
    down(&mut app);
    assert_eq!(window(&app).command, Some(2), "the last command");
    for _ in 0..4 {
        up(&mut app);
    }
    assert_eq!(window(&app).command, Some(0), "the first command");
    assert_eq!(window(&app).selected, Some(2), "the panel stays");

    customize(&mut app, CustomizeMsg::Title("Mine".into()));
    down(&mut app);
    assert_eq!(window(&app).command, Some(0), "typed: not the list's key");

    customize(&mut app, CustomizeMsg::Select(2));
    up(&mut app);
    assert_eq!(window(&app).selected, Some(1));
    assert_eq!(
        window(&app).command,
        None,
        "another panel: no command is picked, as after a click"
    );
    customize(&mut app, CustomizeMsg::AskDelete(Doomed::Panel));
    up(&mut app);
    assert_eq!(window(&app).selected, Some(1), "the popup is over the list");
    customize(&mut app, CustomizeMsg::KeepIt);
    up(&mut app);
    assert_eq!(window(&app).selected, Some(0));
}

#[test]
fn the_arrows_step_through_the_commands_the_search_shows() {
    let mut app = customize_app(1);
    for name in ["MARKA", "SPOTB", "MARKC"] {
        customize(&mut app, CustomizeMsg::Own(own::Msg::New));
        customize(&mut app, CustomizeMsg::Own(own::Msg::Name(name.into())));
    }
    customize(&mut app, CustomizeMsg::Own(own::Msg::Show(true)));
    customize(&mut app, CustomizeMsg::Own(own::Msg::Filter("mark".into())));
    customize(&mut app, CustomizeMsg::Own(own::Msg::Select(0)));
    down(&mut app);
    assert_eq!(window(&app).own.selected, Some(2), "SPOTB is hidden");
    assert_eq!(window(&app).own.name, "MARKC", "the fields follow");
    down(&mut app);
    assert_eq!(window(&app).own.selected, Some(2));
    up(&mut app);
    up(&mut app);
    assert_eq!(window(&app).own.selected, Some(0));
    for typed in [
        own::Msg::Filter(String::new()),
        own::Msg::Label("Mark".into()),
        own::Msg::Tooltip("Marks".into()),
    ] {
        customize(&mut app, CustomizeMsg::Own(own::Msg::Select(0)));
        customize(&mut app, CustomizeMsg::Own(typed));
        down(&mut app);
        assert_eq!(window(&app).own.selected, Some(0), "typed");
    }
}

fn shortcuts_app() -> OpenCADStudio {
    let mut app = customize_app(1);
    customize(&mut app, CustomizeMsg::Shortcuts);
    app.shortcut_editor.shortcut_editor_rows = [("F2", "LINE"), ("F4", "ARC"), ("F6", "PLINE")]
        .map(|(key, command)| (key.to_string(), command.to_string()))
        .to_vec();
    app
}

#[test]
fn the_arrows_step_through_the_shortcuts_the_search_shows() {
    let mut app = shortcuts_app();
    let keys = Message::Shortcut;
    down(&mut app);
    assert_eq!(window(&app).keys_selected, None, "no click in the list yet");
    let _ = app.update(keys(ShortcutMsg::EditorFilter("line".into())));
    customize(&mut app, CustomizeMsg::SelectKey(0));
    down(&mut app);
    assert_eq!(window(&app).keys_selected, Some(2), "ARC is hidden");
    down(&mut app);
    assert_eq!(window(&app).keys_selected, Some(2));
    up(&mut app);
    assert_eq!(window(&app).keys_selected, Some(0));
    let _ = app.update(keys(ShortcutMsg::EditorInput {
        idx: 0,
        field: ShortcutField::Command,
        value: "LINE".into(),
    }));
    down(&mut app);
    assert_eq!(window(&app).keys_selected, Some(0), "typed in a command");
}

#[test]
fn an_arrow_belongs_to_the_shortcut_being_captured() {
    let mut app = shortcuts_app();
    customize(&mut app, CustomizeMsg::SelectKey(0));
    let _ = app.update(Message::Shortcut(ShortcutMsg::CaptureStart(0)));
    down(&mut app);
    assert_eq!(window(&app).keys_selected, Some(0));
    let _ = app.update(Message::Shortcut(ShortcutMsg::CaptureClear));
    let _ = app.update(Message::Shortcut(ShortcutMsg::EditorResetAsk));
    down(&mut app);
    assert_eq!(window(&app).keys_selected, Some(0), "the question is open");
    let _ = app.update(Message::Shortcut(ShortcutMsg::EditorResetDeny));
    down(&mut app);
    assert_eq!(window(&app).keys_selected, Some(1));
}

#[test]
fn the_keys_stay_with_the_page_they_were_given_on() {
    let mut app = customize_app(3);
    customize(&mut app, CustomizeMsg::Select(0));
    // SHORTCUTS brings its page up in the open window.
    app.open_cui_keys_page();
    down(&mut app);
    assert_eq!(window(&app).selected, Some(0));
    assert_eq!(window(&app).keys_selected, None);
}

#[test]
fn the_lists_of_customize_scroll_to_the_reached_row() {
    let keys = |list: List| move |app: &OpenCADStudio| window(app).list_keys[list as usize];
    let id = |list: List| iced::widget::Id::new(list.id());

    let mut app = customize_app(60);
    customize(&mut app, CustomizeMsg::Select(0));
    assert_scrolls(&mut app, id(List::Panels), keys(List::Panels));

    let mut panels = app.ribbon.custom_panels().to_vec();
    panels[0].commands = vec!["LINE".into(); 60];
    app.ribbon.set_custom_panels(panels);
    customize(&mut app, CustomizeMsg::SelectCommand(0));
    assert_scrolls(&mut app, id(List::PanelCommands), keys(List::PanelCommands));

    app.ribbon.set_user_commands(
        (0..60)
            .map(|n| crate::ui::user_commands::UserCommand {
                name: format!("MARK{n}"),
                ..Default::default()
            })
            .collect(),
    );
    customize(&mut app, CustomizeMsg::Own(own::Msg::Show(true)));
    customize(&mut app, CustomizeMsg::Own(own::Msg::Select(0)));
    assert_scrolls(&mut app, id(List::MyCommands), keys(List::MyCommands));

    customize(&mut app, CustomizeMsg::Shortcuts);
    app.shortcut_editor.shortcut_editor_rows = (0..60)
        .map(|n| (format!("CTRL+F{n}"), "LINE".to_string()))
        .collect();
    customize(&mut app, CustomizeMsg::SelectKey(0));
    assert_scrolls(&mut app, id(List::Shortcuts), keys(List::Shortcuts));
}

// ── The Plugin Manager ──

#[cfg(not(target_arch = "wasm32"))]
mod plugins {
    use super::*;
    use crate::ui::messages::PluginMsg;

    /// Three curated plugins and a linked repository.
    fn plugin_app() -> OpenCADStudio {
        let mut app = new_app();
        app.plugins.plugin_registry = ["grids", "pipes", "trees"]
            .map(|name| crate::plugin::external::RegistryEntry {
                repo: format!("owner/{name}"),
                name: format!("Plugin {name}"),
                description: String::new(),
                sha256: Default::default(),
            })
            .to_vec();
        app.prefs.plugin_repos = vec!["owner/roads".into()];
        app.active_modal = Some(ModalKind::PluginManager);
        app
    }

    fn selected(app: &OpenCADStudio) -> Option<&str> {
        app.plugin_ui.selected_plugin_repo.as_deref()
    }

    #[test]
    fn the_arrows_step_through_the_plugins_and_read_each_readme() {
        let mut app = plugin_app();
        down(&mut app);
        assert_eq!(selected(&app), None, "no click in the list yet");
        click(&mut app, "Plugin pipes");
        assert_eq!(selected(&app), Some("owner/pipes"));
        down(&mut app);
        assert_eq!(selected(&app), Some("owner/trees"));
        assert!(
            app.plugins.plugin_readme_loading.contains("owner/trees"),
            "its README is asked for, as after a click"
        );
        down(&mut app);
        down(&mut app);
        assert_eq!(selected(&app), Some("owner/roads"), "the last: Down stops");
        for _ in 0..5 {
            up(&mut app);
        }
        assert_eq!(selected(&app), Some("owner/grids"), "the first: Up stops");
    }

    #[test]
    fn the_arrows_step_through_the_plugins_the_search_shows() {
        let mut app = plugin_app();
        let _ = app.update(Message::Plugin(PluginMsg::ReadmeSelect(
            "owner/grids".into(),
        )));
        let _ = app.update(Message::Plugin(PluginMsg::SearchInput("r".into())));
        down(&mut app);
        assert_eq!(selected(&app), Some("owner/grids"), "typed");
        let _ = app.update(Message::Plugin(PluginMsg::SearchInput("ee".into())));
        let _ = app.update(Message::Plugin(PluginMsg::ReadmeSelect(
            "owner/grids".into(),
        )));
        down(&mut app);
        assert_eq!(
            selected(&app),
            Some("owner/trees"),
            "from a plugin the search hides, the first shown"
        );
        down(&mut app);
        assert_eq!(selected(&app), Some("owner/trees"));
        let _ = app.update(Message::Plugin(PluginMsg::RepoInput("o".into())));
        let _ = app.update(Message::Plugin(PluginMsg::SearchInput(String::new())));
        down(&mut app);
        assert_eq!(selected(&app), Some("owner/trees"), "typed");
    }
}
