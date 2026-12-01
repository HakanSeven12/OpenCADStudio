//! The Selection Sets palette: its rows, their cache, and its actions.

use crate::app::{Message, OpenCADStudio};
use crate::command::StepInput;
use crate::ui::window::named_selections::NamedSelectionsMsg as Msg;
use document::entities::Line;
use document::types::Vector3;
use document::{EntityType, Handle};
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::HistoryMsg;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

fn add_lines(app: &mut OpenCADStudio, count: usize) -> Vec<Handle> {
    let i = app.active_tab;
    (0..count)
        .map(|row| {
            let y = row as f64 * 5.0;
            app.tabs[i]
                .scene
                .add_entity(EntityType::Line(Line::from_points(
                    Vector3::new(0.0, y, 0.0),
                    Vector3::new(10.0, y, 0.0),
                )))
        })
        .collect()
}

fn hex(handles: &[Handle]) -> String {
    handles
        .iter()
        .map(|handle| format!("{:X}", handle.value()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The rows as (name, members, out of reach).
fn rows(app: &OpenCADStudio) -> Vec<(String, usize, usize)> {
    app.palettes.named_selections
        .rows()
        .iter()
        .map(|row| (row.name.clone(), row.members, row.out_of_reach))
        .collect()
}

fn builds() -> usize {
    super::named_selections_palette::ROW_BUILDS.with(|count| count.get())
}

fn open(app: &mut OpenCADStudio) {
    app.palettes.named_selections.show = true;
    let _ = app.update(Message::Noop);
}

fn freeze_layer_of(app: &mut OpenCADStudio, handle: Handle, name: &str) {
    let i = app.active_tab;
    let mut layer = document::tables::Layer::new(name);
    layer.flags.frozen = true;
    let _ = app.tabs[i].scene.session.document.layers.add(layer);
    app.tabs[i]
        .scene
        .session
        .document
        .get_entity_mut(handle)
        .unwrap()
        .common_mut()
        .layer = name.to_string();
}

#[test]
fn the_rows_list_each_set_with_its_counts() {
    let mut app = new_app();
    let lines = add_lines(&mut app, 6);
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE Walls {}", hex(&lines[..3])));
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE doors {}", hex(&lines[3..5])));
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE Axes {}", hex(&lines[5..])));
    freeze_layer_of(&mut app, lines[0], "FROZEN");
    app.tabs[app.active_tab]
        .scene
        .select_entity(lines[3], false);
    let _ = app.run_command_line("ERASE");
    open(&mut app);
    assert_eq!(
        rows(&app),
        vec![
            ("Axes".to_string(), 1, 0),
            ("doors".to_string(), 2, 1),
            ("Walls".to_string(), 3, 1),
        ]
    );
}

#[test]
fn a_message_that_changes_nothing_does_not_build_the_rows_again() {
    let mut app = new_app();
    let lines = add_lines(&mut app, 2);
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE A {}", hex(&lines)));
    open(&mut app);
    let before = builds();
    for _ in 0..5 {
        let _ = app.update(Message::Noop);
    }
    assert_eq!(builds(), before);
}

#[test]
fn a_closed_palette_builds_no_rows() {
    let mut app = new_app();
    let lines = add_lines(&mut app, 2);
    let before = builds();
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE A {}", hex(&lines)));
    let _ = app.update(Message::Noop);
    assert_eq!(builds(), before);
    assert!(rows(&app).is_empty());
}

#[test]
fn the_rows_follow_a_set_change_an_undo_and_a_tab_switch() {
    let mut app = new_app();
    let lines = add_lines(&mut app, 2);
    open(&mut app);
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE A {}", hex(&lines)));
    let _ = app.update(Message::Noop);
    assert_eq!(rows(&app), vec![("A".to_string(), 2, 0)]);
    let _ = app.dispatch_command(&format!("NAMEDSEL REMOVE A {}", hex(&lines[..1])));
    let _ = app.update(Message::Noop);
    assert_eq!(rows(&app), vec![("A".to_string(), 1, 0)]);
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(rows(&app), vec![("A".to_string(), 2, 0)]);

    let first = app.active_tab;
    app.push_test_document();
    let second = app.tabs.len() - 1;
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::Switch(second)));
    assert_ne!(app.active_tab, first);
    assert!(rows(&app).is_empty(), "the other drawing has no sets");
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::Switch(first)));
    assert_eq!(
        rows(&app),
        vec![("A".to_string(), 2, 0)],
        "back to the first"
    );
}

#[test]
fn a_layer_lock_or_a_hide_builds_the_rows_again() {
    let mut app = new_app();
    let lines = add_lines(&mut app, 3);
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE A {}", hex(&lines)));
    open(&mut app);
    assert_eq!(rows(&app), vec![("A".to_string(), 3, 0)]);

    let i = app.active_tab;
    let mut locked = document::tables::Layer::new("LOCKED");
    locked.flags.locked = true;
    let _ = app.tabs[i].scene.session.document.layers.add(locked);
    app.tabs[i]
        .scene
        .session
        .document
        .get_entity_mut(lines[0])
        .unwrap()
        .common_mut()
        .layer = "LOCKED".to_string();
    app.set_pick_locked(false);
    let _ = app.update(Message::Noop);
    let locked_rows = rows(&app);
    app.set_pick_locked(true);
    assert_eq!(
        locked_rows,
        vec![("A".to_string(), 3, 1)],
        "a locked member"
    );
    let _ = app.update(Message::Noop);
    assert_eq!(
        rows(&app),
        vec![("A".to_string(), 3, 0)],
        "PICKLOCKED back on"
    );

    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(lines[1], false);
    let _ = app.run_command_line("HIDEOBJECTS");
    let _ = app.update(Message::Noop);
    assert_eq!(
        rows(&app),
        vec![("A".to_string(), 3, 1)],
        "the hidden member"
    );
}

#[test]
fn the_pick_is_dropped_when_its_set_is_gone() {
    let mut app = new_app();
    let lines = add_lines(&mut app, 1);
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE A {}", hex(&lines)));
    open(&mut app);
    app.palettes.named_selections.picked = Some("A".to_string());
    let _ = app.dispatch_command("NAMEDSEL DELETE A");
    let _ = app.update(Message::Noop);
    assert_eq!(app.palettes.named_selections.picked, None);
}

fn send(app: &mut OpenCADStudio, msg: Msg) {
    let _ = app.update(Message::NamedSelections(msg));
}

fn selected(app: &OpenCADStudio) -> Vec<Handle> {
    let mut handles: Vec<Handle> = app.tabs[app.active_tab]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, _)| handle)
        .collect();
    handles.sort_by_key(|handle| handle.value());
    handles
}

fn members(app: &OpenCADStudio, name: &str) -> Option<Vec<Handle>> {
    app.tabs[app.active_tab]
        .scene
        .named_selection(name)
        .map(|(_, members)| members)
}

fn out(app: &OpenCADStudio) -> String {
    app.command_line.history_plain_text()
}

fn pick(app: &mut OpenCADStudio, name: &str, add: bool) {
    send(
        app,
        Msg::Pick {
            name: name.to_string(),
            add,
        },
    );
}

/// An app with set A = lines 0..2 and set B = line 2, the palette open.
fn with_sets() -> (OpenCADStudio, Vec<Handle>) {
    let mut app = new_app();
    let lines = add_lines(&mut app, 4);
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE A {}", hex(&lines[..2])));
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE B {}", hex(&lines[2..3])));
    open(&mut app);
    (app, lines)
}

#[test]
fn a_click_selects_the_set_and_replaces_the_selection() {
    let (mut app, lines) = with_sets();
    app.tabs[app.active_tab]
        .scene
        .select_entity(lines[3], false);
    pick(&mut app, "A", false);
    assert_eq!(selected(&app), lines[..2].to_vec());
    assert_eq!(app.palettes.named_selections.picked.as_deref(), Some("A"));
}

#[test]
fn shift_click_adds_the_set_to_the_selection() {
    let (mut app, lines) = with_sets();
    pick(&mut app, "A", false);
    pick(&mut app, "B", true);
    assert_eq!(selected(&app), lines[..3].to_vec());
}

#[test]
fn a_click_on_a_set_out_of_reach_says_why() {
    let (mut app, lines) = with_sets();
    freeze_layer_of(&mut app, lines[2], "FROZEN");
    pick(&mut app, "B", false);
    assert!(selected(&app).is_empty());
    assert!(
        out(&app).contains("1 hidden or locked objects not selected."),
        "{}",
        out(&app)
    );
}

#[test]
fn save_saves_the_selection_under_the_typed_name() {
    let (mut app, lines) = with_sets();
    app.tabs[app.active_tab]
        .scene
        .select_entity(lines[3], false);
    send(&mut app, Msg::SaveStart);
    send(&mut app, Msg::SaveName("Doors".into()));
    send(&mut app, Msg::SaveSubmit);
    assert_eq!(members(&app, "Doors"), Some(vec![lines[3]]));
    assert_eq!(app.palettes.named_selections.save_name, None, "the name box closes");
    assert_eq!(app.palettes.named_selections.picked.as_deref(), Some("Doors"));
}

#[test]
fn save_with_nothing_selected_asks_for_objects_first() {
    let (mut app, lines) = with_sets();
    send(&mut app, Msg::SaveStart);
    send(&mut app, Msg::SaveName("Doors".into()));
    send(&mut app, Msg::SaveSubmit);
    let i = app.active_tab;
    assert!(app.tabs[i]
        .active_cmd
        .as_ref()
        .is_some_and(|command| command.selection_gathering().map_or(false, |cap| cap.is_selection_gathering())));
    let _ = app.feed_command(StepInput::SelectionComplete(vec![lines[3]]));
    assert_eq!(members(&app, "Doors"), Some(vec![lines[3]]));
}

#[test]
fn a_save_under_a_bad_name_is_refused_and_keeps_the_box() {
    let (mut app, lines) = with_sets();
    app.tabs[app.active_tab]
        .scene
        .select_entity(lines[3], false);
    send(&mut app, Msg::SaveStart);
    send(&mut app, Msg::SaveName("two words".into()));
    send(&mut app, Msg::SaveSubmit);
    assert!(members(&app, "two").is_none());
    assert!(
        out(&app).contains("NAMEDSEL: a selection set name has no spaces."),
        "{}",
        out(&app)
    );
    assert_eq!(app.palettes.named_selections.save_name.as_deref(), Some("two words"));
}

#[test]
fn add_and_remove_change_the_picked_set_in_one_undo_step() {
    let (mut app, lines) = with_sets();
    pick(&mut app, "A", false);
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(lines[3], false);
    send(&mut app, Msg::Add);
    assert_eq!(members(&app, "A"), Some(vec![lines[0], lines[1], lines[3]]));
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(lines[0], false);
    send(&mut app, Msg::Remove);
    assert_eq!(members(&app, "A"), Some(vec![lines[1], lines[3]]));
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(members(&app, "A"), Some(vec![lines[0], lines[1], lines[3]]));
}

#[test]
fn add_with_nothing_selected_asks_for_objects_and_esc_changes_nothing() {
    let (mut app, lines) = with_sets();
    pick(&mut app, "A", false);
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    send(&mut app, Msg::Add);
    assert!(app.tabs[i]
        .active_cmd
        .as_ref()
        .is_some_and(|command| command.selection_gathering().map_or(false, |cap| cap.is_selection_gathering())));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(app.tabs[i].active_cmd.is_none(), "Esc ends the command");
    assert_eq!(members(&app, "A"), Some(lines[..2].to_vec()));

    send(&mut app, Msg::Add);
    let _ = app.feed_command(StepInput::SelectionComplete(vec![lines[3]]));
    assert_eq!(members(&app, "A"), Some(vec![lines[0], lines[1], lines[3]]));
}

#[test]
fn rename_to_a_used_or_spaced_name_is_refused() {
    let (mut app, _) = with_sets();
    pick(&mut app, "A", false);
    send(&mut app, Msg::RenameStart);
    send(&mut app, Msg::RenameName("B".into()));
    send(&mut app, Msg::RenameSubmit);
    assert!(members(&app, "A").is_some(), "A keeps its name");
    assert!(out(&app).contains("already exists"), "{}", out(&app));
    assert!(app.palettes.named_selections.rename.is_some(), "the box stays open");

    send(&mut app, Msg::RenameName("C D".into()));
    send(&mut app, Msg::RenameSubmit);
    assert!(members(&app, "A").is_some() && members(&app, "C").is_none());

    send(&mut app, Msg::RenameName("Frame".into()));
    send(&mut app, Msg::RenameSubmit);
    assert!(members(&app, "A").is_none() && members(&app, "Frame").is_some());
    assert_eq!(app.palettes.named_selections.picked.as_deref(), Some("Frame"));
    assert_eq!(app.palettes.named_selections.rename, None);
}

#[test]
fn delete_removes_the_set_and_keeps_its_objects() {
    let (mut app, lines) = with_sets();
    pick(&mut app, "A", false);
    send(&mut app, Msg::Delete);
    assert!(members(&app, "A").is_none());
    assert!(app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity(lines[0])
        .is_some());
    assert_eq!(app.palettes.named_selections.picked, None);
}

#[test]
fn hide_and_isolate_act_on_the_set_members() {
    let (mut app, lines) = with_sets();
    pick(&mut app, "B", false);
    send(&mut app, Msg::Hide);
    let i = app.active_tab;
    assert!(app.tabs[i].scene.entity_temporarily_hidden(lines[2]));
    assert!(!app.tabs[i].scene.entity_temporarily_hidden(lines[0]));
    let _ = app.dispatch_command("UNISOLATEOBJECTS");

    pick(&mut app, "A", false);
    send(&mut app, Msg::Isolate);
    assert!(!app.tabs[i].scene.entity_temporarily_hidden(lines[0]));
    assert!(app.tabs[i].scene.entity_temporarily_hidden(lines[2]));
}

#[test]
fn the_pick_goes_when_an_undo_removes_its_set() {
    let (mut app, lines) = with_sets();
    app.tabs[app.active_tab]
        .scene
        .select_entity(lines[3], false);
    send(&mut app, Msg::SaveStart);
    send(&mut app, Msg::SaveName("C".into()));
    send(&mut app, Msg::SaveSubmit);
    assert_eq!(app.palettes.named_selections.picked.as_deref(), Some("C"));
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(app.palettes.named_selections.picked, None);
}

fn chrome() -> crate::ui::dock::Chrome {
    crate::ui::dock::Chrome {
        auto_collapse: false,
        floating: false,
        title_hovered: false,
    }
}

fn messages_of_a_click(app: &OpenCADStudio, label: &str) -> Vec<Message> {
    let _one = crate::headless_ui_lock();
    let view = crate::ui::window::named_selections::view(&app.palettes.named_selections, 280.0, chrome());
    let mut ui = iced_test::simulator(view);
    ui.click(label).expect(label);
    ui.into_messages().collect()
}

#[test]
fn the_palette_shows_each_set_with_its_counts() {
    let (mut app, lines) = with_sets();
    freeze_layer_of(&mut app, lines[0], "FROZEN");
    let _ = app.update(Message::Noop);
    let _one = crate::headless_ui_lock();
    let view = crate::ui::window::named_selections::view(&app.palettes.named_selections, 280.0, chrome());
    let mut ui = iced_test::simulator(view);
    for label in ["A", "2 (1)", "B", "1"] {
        assert!(ui.find(label).is_ok(), "{label}");
    }
}

#[test]
fn an_empty_drawing_says_how_to_make_a_set() {
    let mut app = new_app();
    open(&mut app);
    let _one = crate::headless_ui_lock();
    let view = crate::ui::window::named_selections::view(&app.palettes.named_selections, 280.0, chrome());
    let mut ui = iced_test::simulator(view);
    assert!(ui
        .find("No selection sets. Select objects and click Save…")
        .is_ok());
}

#[test]
fn the_buttons_that_need_a_set_are_off_with_no_pick() {
    let (mut app, _) = with_sets();
    for label in ["Add", "Remove", "Rename", "Delete", "Hide", "Isolate"] {
        assert!(
            messages_of_a_click(&app, label).is_empty(),
            "{label} with no pick"
        );
    }
    assert!(
        !messages_of_a_click(&app, "Save…").is_empty(),
        "Save needs no pick"
    );
    pick(&mut app, "A", false);
    for label in ["Add", "Remove", "Rename", "Delete", "Hide", "Isolate"] {
        assert!(
            !messages_of_a_click(&app, label).is_empty(),
            "{label} with a pick"
        );
    }
}

#[test]
fn a_click_on_a_row_picks_its_set() {
    let (app, _) = with_sets();
    let messages = messages_of_a_click(&app, "B");
    assert!(
        messages.iter().any(|message| matches!(
            message,
            Message::NamedSelections(Msg::Pick { name, add: false }) if name == "B"
        )),
        "{messages:?}"
    );
}

#[test]
fn shift_click_on_a_row_adds_its_set() {
    let (mut app, lines) = with_sets();
    pick(&mut app, "A", false);
    app.keys.shift_down = true;
    pick(&mut app, "B", false);
    app.keys.shift_down = false;
    assert_eq!(selected(&app), lines[..3].to_vec());
}

#[test]
fn a_long_list_builds_only_the_rows_in_view() {
    use crate::ui::window::named_selections::shown_rows;
    // 18 px rows, 10 spare rows each side.
    assert_eq!(crate::ui::style::kit_metrics::ROW_H, 18.0);
    assert_eq!(shown_rows(500, 0.0, 200.0), 0..22);
    assert_eq!(shown_rows(500, 5_000.0, 200.0), 267..299);
    assert_eq!(
        shown_rows(500, 1.0e9, 200.0),
        478..500,
        "an offset past the end shows the end"
    );
    assert_eq!(
        shown_rows(500, 0.0, 0.0),
        0..99,
        "no height yet: 1,600 px are assumed"
    );
    assert_eq!(shown_rows(3, 0.0, 0.0), 0..3, "a short list is all built");
}

#[test]
fn namedselopen_and_namedselclose_show_and_hide_the_palette() {
    let (mut app, _) = with_sets();
    app.palettes.named_selections.show = false;
    let _ = app.dispatch_command("NAMEDSELOPEN");
    assert!(app.palettes.named_selections.show);
    assert!(app.dock_panel_visible(crate::ui::dock::PanelId::NamedSelections));
    let _ = app.update(Message::Noop);
    assert_eq!(rows(&app).len(), 2, "the rows are built when it opens");
    let _ = app.dispatch_command("NAMEDSELCLOSE");
    assert!(!app.palettes.named_selections.show);
}

#[test]
fn the_groups_panel_has_the_selection_sets_tool() {
    use crate::modules::{CadModule, RibbonItem};
    let module = crate::modules::draw::DrawModule;
    let groups = module
        .ribbon_groups()
        .iter()
        .find(|group| group.title == "Groups")
        .expect("the Groups panel");
    assert!(groups.tools.iter().any(|tool| matches!(
        tool,
        RibbonItem::Tool(tool) if tool.id == "NAMEDSELOPEN"
    )));
}

fn open_rename(app: &mut OpenCADStudio, name: &str, text: &str) {
    pick(app, name, false);
    send(app, Msg::RenameStart);
    send(app, Msg::RenameName(text.into()));
}

#[test]
fn a_click_on_another_set_closes_the_rename_box() {
    let (mut app, _) = with_sets();
    open_rename(&mut app, "A", "Frame");
    pick(&mut app, "B", false);
    assert_eq!(app.palettes.named_selections.rename, None);
    send(&mut app, Msg::RenameSubmit);
    assert!(
        members(&app, "B").is_some() && members(&app, "Frame").is_none(),
        "B keeps its name"
    );
}

#[test]
fn the_rename_box_closes_when_its_set_goes_or_the_palette_closes() {
    let (mut app, _) = with_sets();
    open_rename(&mut app, "A", "Frame");
    let _ = app.dispatch_command("NAMEDSEL DELETE A");
    let _ = app.update(Message::Noop);
    assert_eq!(app.palettes.named_selections.rename, None, "its set is gone");

    open_rename(&mut app, "B", "Frame");
    send(&mut app, Msg::RenameCancel);
    assert_eq!(app.palettes.named_selections.rename, None, "Cancel");

    open_rename(&mut app, "B", "Frame");
    let _ = app.update(Message::Dock(crate::ui::dock::DockMsg::Close(
        crate::ui::dock::PanelId::NamedSelections,
    )));
    assert!(!app.palettes.named_selections.show);
    assert_eq!(app.palettes.named_selections.rename, None, "the dock's close button");
}

#[test]
fn a_tab_switch_drops_the_pick_and_the_boxes() {
    let (mut app, _) = with_sets();
    let first = app.active_tab;
    open_rename(&mut app, "A", "Frame");
    send(&mut app, Msg::SaveStart);
    app.push_test_document();
    let second = app.tabs.len() - 1;
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::Switch(second)));
    assert_eq!(app.palettes.named_selections.picked, None);
    assert_eq!(app.palettes.named_selections.rename, None);
    assert_eq!(app.palettes.named_selections.save_name, None);
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::Switch(first)));
    assert_eq!(
        app.palettes.named_selections.picked, None,
        "a pick is not carried back"
    );
}

#[test]
fn add_with_nothing_selected_cancels_the_running_command_first() {
    let (mut app, lines) = with_sets();
    pick(&mut app, "A", false);
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    let _ = app.run_command_line("LINE");
    let _ = app.feed_command(StepInput::Point(glam::DVec3::ZERO));
    let _ = app.update(Message::Noop);
    assert!(app.tabs[i]
        .active_cmd
        .as_ref()
        .is_some_and(|command| command.name() == "LINE"));
    app.tabs[i].scene.previews.preview_wires = vec![Default::default()];
    send(&mut app, Msg::Add);
    assert!(app.tabs[i]
        .active_cmd
        .as_ref()
        .is_some_and(|command| command.name() == "NAMEDSEL" && command.selection_gathering().map_or(false, |cap| cap.is_selection_gathering())));
    assert!(
        app.tabs[i].scene.previews.preview_wires.is_empty(),
        "LINE's rubber band is cleared"
    );
    let _ = app.feed_command(StepInput::SelectionComplete(vec![lines[3]]));
    assert_eq!(members(&app, "A"), Some(vec![lines[0], lines[1], lines[3]]));
}

#[test]
fn the_status_line_counts_members_that_cannot_be_picked() {
    let (mut app, lines) = with_sets();
    app.tabs[app.active_tab]
        .scene
        .select_entity(lines[0], false);
    let _ = app.run_command_line("ERASE");
    let _ = app.update(Message::Noop);
    pick(&mut app, "A", false);
    let _one = crate::headless_ui_lock();
    let view = crate::ui::window::named_selections::view(&app.palettes.named_selections, 280.0, chrome());
    let mut ui = iced_test::simulator(view);
    assert!(ui.find("1 of 2 members cannot be picked now").is_ok());
}

/// The height that `element` takes in a list `width` wide, and the number
/// of its children.
fn laid_out(mut element: iced::Element<'_, Message>, width: f32) -> (f32, usize) {
    use iced::advanced::{layout, widget};
    let renderer = iced_test::futures::futures::executor::block_on(
        <iced::Renderer as iced_test::core::renderer::Headless>::new(
            iced_test::core::renderer::Settings::default(),
            std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
        ),
    )
    .expect("headless renderer");
    let mut tree = widget::Tree::new(element.as_widget());
    tree.diff(element.as_widget_mut());
    let limits = layout::Limits::new(iced::Size::ZERO, iced::Size::new(width, f32::INFINITY));
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    (node.size().height, node.children().len())
}

#[test]
fn the_list_is_as_tall_as_all_its_rows_and_builds_only_those_in_view() {
    use crate::ui::window::named_selections::{list_view, shown_rows};
    let mut app = new_app();
    let lines = add_lines(&mut app, 1);
    for n in 0..500 {
        let _ = app.dispatch_command(&format!("NAMEDSEL SAVE S{n:03} {}", hex(&lines)));
    }
    open(&mut app);
    let total = 500.0 * crate::ui::style::kit_metrics::ROW_H;
    for offset in [0.0, 5_000.0, 1.0e9] {
        send(
            &mut app,
            Msg::Scrolled {
                offset,
                height: 200.0,
            },
        );
        let shown = shown_rows(500, offset, 200.0);
        let spacers = usize::from(shown.start > 0) + usize::from(shown.end < 500);
        let _one = crate::headless_ui_lock();
        let (height, children) = laid_out(list_view(&app.palettes.named_selections), 280.0);
        assert!(
            (height - total).abs() < 0.5,
            "offset {offset}: {height} for {total}"
        );
        assert_eq!(children, shown.len() + spacers, "offset {offset}");
    }
}

#[test]
fn the_status_line_is_not_shown_when_every_member_can_be_picked() {
    let (mut app, _) = with_sets();
    pick(&mut app, "A", false);
    let _one = crate::headless_ui_lock();
    let view = crate::ui::window::named_selections::view(&app.palettes.named_selections, 280.0, chrome());
    let mut ui = iced_test::simulator(view);
    assert!(ui.find("0 of 2 members cannot be picked now").is_err());
}

#[test]
fn remove_with_nothing_selected_asks_for_objects_first() {
    let (mut app, lines) = with_sets();
    pick(&mut app, "A", false);
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    send(&mut app, Msg::Remove);
    assert!(app.tabs[i]
        .active_cmd
        .as_ref()
        .is_some_and(|command| command.selection_gathering().map_or(false, |cap| cap.is_selection_gathering())));
    let _ = app.feed_command(StepInput::SelectionComplete(vec![lines[0]]));
    assert_eq!(members(&app, "A"), Some(vec![lines[1]]));
}

#[test]
fn the_palette_hides_on_clean_screen_and_on_the_start_tab() {
    use crate::ui::dock::PanelId;
    let (mut app, _) = with_sets();
    assert!(app.dock_panel_visible(PanelId::NamedSelections));
    app.clean_screen_saved.clean_screen = true;
    assert!(
        !app.dock_panel_visible(PanelId::NamedSelections),
        "clean screen"
    );
    app.clean_screen_saved.clean_screen = false;

    let mut start = OpenCADStudio::new_for_test();
    assert!(start.tabs[start.active_tab].is_start);
    start.palettes.named_selections.show = true;
    assert!(
        !start.dock_panel_visible(PanelId::NamedSelections),
        "the Start tab"
    );
}
