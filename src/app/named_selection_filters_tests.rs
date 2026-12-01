//! Quick Select and FILTER send their matches to a saved selection set.

use crate::app::{Message, OpenCADStudio, QSelectResult, QSelectTarget};
use crate::ui::messages::{FilterMsg, QSelectMsg};
use document::entities::Line;
use document::types::Vector3;
use document::{EntityType, Handle};

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

/// `count` lines; line `n` runs from (0, 5n) to (10, 5n).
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

fn qselect(app: &mut OpenCADStudio, msg: QSelectMsg) {
    let _ = app.update(Message::QSelect(msg));
}

fn filter(app: &mut OpenCADStudio, msg: FilterMsg) {
    let _ = app.update(Message::FilterDialog(msg));
}

#[test]
fn quick_select_keeps_the_target_and_the_set_name() {
    let mut app = new_app();
    add_lines(&mut app, 2);
    qselect(&mut app, QSelectMsg::Open);
    let state = app.dialogs.qselect.as_ref().expect("Quick Select is open");
    assert_eq!(state.target, QSelectTarget::Selection);
    assert_eq!(state.set_name, "");
    qselect(&mut app, QSelectMsg::SetTarget(QSelectTarget::Set));
    qselect(&mut app, QSelectMsg::SetSetName("Doors".into()));
    let state = app.dialogs.qselect.as_ref().unwrap();
    assert_eq!(state.target, QSelectTarget::Set);
    assert_eq!(state.set_name, "Doors");
}

#[test]
fn filter_keeps_the_target_and_the_set_name() {
    let mut app = new_app();
    add_lines(&mut app, 2);
    filter(&mut app, FilterMsg::Open(None));
    let state = app.dialogs.filter_dialog.as_ref().expect("FILTER is open");
    assert_eq!(state.target, QSelectTarget::Selection);
    filter(&mut app, FilterMsg::Target(QSelectTarget::Set));
    filter(&mut app, FilterMsg::SetName("Doors".into()));
    let state = app.dialogs.filter_dialog.as_ref().unwrap();
    assert_eq!(state.target, QSelectTarget::Set);
    assert_eq!(state.set_name, "Doors");
}

#[test]
fn advanced_carries_the_target_into_filter() {
    let mut app = new_app();
    add_lines(&mut app, 2);
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetTarget(QSelectTarget::Set));
    qselect(&mut app, QSelectMsg::SetSetName("Doors".into()));
    qselect(&mut app, QSelectMsg::SetResult(QSelectResult::Add));
    qselect(&mut app, QSelectMsg::Advanced);
    let state = app.dialogs.filter_dialog.as_ref().expect("FILTER took over");
    assert_eq!(state.target, QSelectTarget::Set);
    assert_eq!(state.set_name, "Doors");
    assert_eq!(state.result, QSelectResult::Add);
}

#[test]
fn each_open_starts_with_the_selection_as_target() {
    let mut app = new_app();
    add_lines(&mut app, 2);
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetTarget(QSelectTarget::Set));
    qselect(&mut app, QSelectMsg::SetSetName("Doors".into()));
    qselect(&mut app, QSelectMsg::Close);
    qselect(&mut app, QSelectMsg::Open);
    let state = app.dialogs.qselect.as_ref().unwrap();
    assert_eq!(state.target, QSelectTarget::Selection);
    assert_eq!(state.set_name, "");
}

use crate::app::{QSelectMode, SetTargetProblem};

/// Two lines and a circle; the circle is selected.
fn drawing() -> (OpenCADStudio, Vec<Handle>, Handle) {
    let mut app = new_app();
    let lines = add_lines(&mut app, 2);
    let i = app.active_tab;
    let circle = app.tabs[i].scene.add_entity(EntityType::Circle(
        document::entities::Circle::from_center_radius(Vector3::new(50.0, 50.0, 0.0), 2.0),
    ));
    app.tabs[i].scene.select_entity(circle, true);
    (app, lines, circle)
}

fn sorted(mut handles: Vec<Handle>) -> Vec<Handle> {
    handles.sort_by_key(|handle| handle.value());
    handles
}

fn members(app: &OpenCADStudio, name: &str) -> Option<Vec<Handle>> {
    app.tabs[app.active_tab]
        .scene
        .named_selection(name)
        .map(|(_, members)| sorted(members))
}

fn selected(app: &OpenCADStudio) -> Vec<Handle> {
    sorted(
        app.tabs[app.active_tab]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(handle, _)| handle)
            .collect(),
    )
}

fn hex(handles: &[Handle]) -> String {
    handles
        .iter()
        .map(|handle| format!("{:X}", handle.value()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Quick Select for every Line, sent to set `name` with `result`.
fn quick_select_lines_to(app: &mut OpenCADStudio, name: &str, result: QSelectResult) {
    qselect(app, QSelectMsg::Open);
    qselect(app, QSelectMsg::SetType(Some("Line".into())));
    qselect(app, QSelectMsg::SetTarget(QSelectTarget::Set));
    qselect(app, QSelectMsg::SetSetName(name.into()));
    qselect(app, QSelectMsg::SetResult(result));
    qselect(app, QSelectMsg::Apply);
}

/// The same through FILTER (Quick Select's conditions carried by Advanced).
fn filter_lines_to(app: &mut OpenCADStudio, name: &str, result: QSelectResult) {
    qselect(app, QSelectMsg::Open);
    qselect(app, QSelectMsg::SetType(Some("Line".into())));
    qselect(app, QSelectMsg::Advanced);
    filter(app, FilterMsg::Target(QSelectTarget::Set));
    filter(app, FilterMsg::SetName(name.into()));
    filter(app, FilterMsg::Result(result));
    filter(app, FilterMsg::Apply);
}

#[test]
fn quick_select_new_saves_the_matches_as_a_set_and_keeps_the_selection() {
    let (mut app, lines, circle) = drawing();
    quick_select_lines_to(&mut app, "S", QSelectResult::New);
    assert_eq!(members(&app, "S"), Some(lines));
    assert_eq!(selected(&app), vec![circle]);
    assert!(app.dialogs.qselect.is_none(), "the dialog closes");
}

#[test]
fn filter_new_saves_the_matches_as_a_set_and_keeps_the_selection() {
    let (mut app, lines, circle) = drawing();
    filter_lines_to(&mut app, "S", QSelectResult::New);
    assert_eq!(members(&app, "S"), Some(lines));
    assert_eq!(selected(&app), vec![circle]);
    assert!(app.dialogs.filter_dialog.is_none(), "the dialog closes");
}

#[test]
fn new_replaces_a_set_of_that_name() {
    let (mut app, lines, circle) = drawing();
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE S {}", hex(&[circle])));
    quick_select_lines_to(&mut app, "S", QSelectResult::New);
    assert_eq!(members(&app, "S"), Some(lines));
}

#[test]
fn quick_select_add_and_remove_change_the_named_set() {
    let (mut app, lines, circle) = drawing();
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE S {}", hex(&[circle])));
    quick_select_lines_to(&mut app, "S", QSelectResult::Add);
    assert_eq!(
        members(&app, "S"),
        Some(sorted(vec![lines[0], lines[1], circle]))
    );
    quick_select_lines_to(&mut app, "S", QSelectResult::Remove);
    assert_eq!(members(&app, "S"), Some(vec![circle]));
}

#[test]
fn filter_add_and_remove_change_the_named_set() {
    let (mut app, lines, circle) = drawing();
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE S {}", hex(&[circle])));
    filter_lines_to(&mut app, "S", QSelectResult::Add);
    assert_eq!(
        members(&app, "S"),
        Some(sorted(vec![lines[0], lines[1], circle]))
    );
    filter_lines_to(&mut app, "S", QSelectResult::Remove);
    assert_eq!(members(&app, "S"), Some(vec![circle]));
}

#[test]
fn add_or_remove_to_a_set_that_does_not_exist_is_refused() {
    use crate::app::set_target_problem;
    assert_eq!(
        set_target_problem(QSelectTarget::Set, QSelectResult::Add, "GHOST", true, false),
        Some(SetTargetProblem::NoSuchSet)
    );
    assert_eq!(
        set_target_problem(QSelectTarget::Set, QSelectResult::New, "GHOST", true, false),
        None,
        "New makes the set"
    );
    let (mut app, _, _) = drawing();
    for result in [QSelectResult::Add, QSelectResult::Remove] {
        quick_select_lines_to(&mut app, "GHOST", result);
        assert!(members(&app, "GHOST").is_none(), "no set is made");
        let state = app.dialogs.qselect.as_ref().expect("the dialog stays open");
        assert!(state.error.is_some(), "and says why");
        qselect(&mut app, QSelectMsg::Close);
        filter_lines_to(&mut app, "GHOST", result);
        assert!(members(&app, "GHOST").is_none());
        assert!(app.dialogs.filter_dialog.is_some(), "FILTER stays open");
        filter(&mut app, FilterMsg::Close);
    }
}

#[test]
fn a_name_that_is_missing_spaced_or_invalid_is_refused() {
    let (app, _, _) = drawing();
    let i = app.active_tab;
    let problem = |app: &OpenCADStudio, name: &str| {
        app.set_target_problem_in(i, QSelectTarget::Set, QSelectResult::New, name)
    };
    assert_eq!(problem(&app, ""), Some(SetTargetProblem::NoName));
    assert_eq!(problem(&app, "  "), Some(SetTargetProblem::NoName));
    assert_eq!(problem(&app, "A B"), Some(SetTargetProblem::HasSpace));
    assert_eq!(problem(&app, "A*B"), Some(SetTargetProblem::InvalidName));
    assert_eq!(problem(&app, "Doors"), None);
    assert_eq!(
        app.set_target_problem_in(i, QSelectTarget::Selection, QSelectResult::New, ""),
        None,
        "the selection needs no name"
    );
    let (mut app, _, _) = drawing();
    for name in ["", "A B", "A*B"] {
        quick_select_lines_to(&mut app, name, QSelectResult::New);
        assert!(
            app.dialogs.qselect
                .as_ref()
                .is_some_and(|state| state.error.is_some()),
            "{name:?}"
        );
        assert!(app.tabs[app.active_tab].scene.named_selections().is_empty());
        qselect(&mut app, QSelectMsg::Close);
    }
}

#[test]
fn do_not_match_sends_the_other_objects_to_the_set() {
    let (mut app, _, circle) = drawing();
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    qselect(&mut app, QSelectMsg::SetMode(QSelectMode::Exclude));
    qselect(&mut app, QSelectMsg::SetTarget(QSelectTarget::Set));
    qselect(&mut app, QSelectMsg::SetSetName("S".into()));
    qselect(&mut app, QSelectMsg::Apply);
    assert_eq!(members(&app, "S"), Some(vec![circle]));
}

#[test]
fn one_undo_puts_the_set_back_and_the_selection_is_unchanged() {
    let (mut app, _, circle) = drawing();
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE S {}", hex(&[circle])));
    let before = selected(&app);
    quick_select_lines_to(&mut app, "S", QSelectResult::New);
    assert_ne!(members(&app, "S"), Some(vec![circle]));
    let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
    assert_eq!(
        members(&app, "S"),
        Some(vec![circle]),
        "the old set is back"
    );
    quick_select_lines_to(&mut app, "T", QSelectResult::New);
    assert!(members(&app, "T").is_some());
    let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
    assert!(members(&app, "T").is_none(), "the new set is gone");
    assert_eq!(selected(&app), before);
}

#[test]
fn the_palette_lists_the_set_saved_from_quick_select() {
    let (mut app, _, _) = drawing();
    let _ = app.dispatch_command("NAMEDSELOPEN");
    quick_select_lines_to(&mut app, "S", QSelectResult::New);
    let _ = app.update(Message::Noop);
    assert!(app
        .palettes.named_selections
        .rows()
        .iter()
        .any(|row| row.name == "S"));
}

fn quick_select_view_messages(app: &OpenCADStudio, click: &str) -> Vec<Message> {
    let _one = crate::headless_ui_lock();
    let dialog = app.qselect_dialog().expect("Quick Select is open");
    let mut ui = iced_test::simulator(dialog);
    ui.click(click)
        .unwrap_or_else(|_| panic!("{click:?} is shown"));
    ui.into_messages().collect()
}

fn quick_select_shows(app: &OpenCADStudio, text: &str) -> bool {
    let _one = crate::headless_ui_lock();
    let dialog = app.qselect_dialog().expect("Quick Select is open");
    let mut ui = iced_test::simulator(dialog);
    ui.find(text).is_ok()
}

fn filter_shows(app: &OpenCADStudio, text: &str) -> bool {
    let _one = crate::headless_ui_lock();
    let state = app.dialogs.filter_dialog.as_ref().expect("FILTER is open");
    let mut ui = iced_test::simulator(app.filter_tool_content(state, iced::Vector::ZERO));
    ui.find(text).is_ok()
}

fn applies(messages: &[Message]) -> bool {
    messages
        .iter()
        .any(|message| matches!(message, Message::QSelect(QSelectMsg::Apply)))
}

#[test]
fn quick_select_shows_the_target_row_and_names_the_set_on_the_button() {
    let (mut app, lines, _) = drawing();
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    assert!(quick_select_shows(&app, "Target"));
    qselect(&mut app, QSelectMsg::SetTarget(QSelectTarget::Set));
    qselect(&mut app, QSelectMsg::SetSetName("Doors".into()));
    assert!(applies(&quick_select_view_messages(
        &app,
        "Save 2 as Doors"
    )));
    qselect(&mut app, QSelectMsg::SetResult(QSelectResult::Add));
    let refusal = "NAMEDSEL: no selection set named 'Doors'.";
    assert!(
        !applies(&quick_select_view_messages(&app, refusal)),
        "Select is off"
    );
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE Doors {}", hex(&lines[..1])));
    assert!(quick_select_shows(&app, "Add 2 to Doors"));
    qselect(&mut app, QSelectMsg::SetResult(QSelectResult::Remove));
    assert!(quick_select_shows(&app, "Remove 2 from Doors"));
    qselect(&mut app, QSelectMsg::SetSetName(String::new()));
    assert!(quick_select_shows(&app, "Name the set first"));
}

#[test]
fn filter_shows_the_target_row_and_names_the_set_on_the_button() {
    let (mut app, _, _) = drawing();
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    qselect(&mut app, QSelectMsg::Advanced);
    assert!(filter_shows(&app, "Target"));
    filter(&mut app, FilterMsg::Target(QSelectTarget::Set));
    filter(&mut app, FilterMsg::SetName("Doors".into()));
    assert!(filter_shows(&app, "Save 2 as Doors"));
    filter(&mut app, FilterMsg::Result(QSelectResult::Add));
    assert!(filter_shows(
        &app,
        "NAMEDSEL: no selection set named 'Doors'."
    ));
}

#[test]
fn the_saved_names_list_fills_the_name() {
    let (mut app, lines, _) = drawing();
    for name in ["Doors", "Doorframes", "Walls"] {
        let _ = app.dispatch_command(&format!("NAMEDSEL SAVE {name} {}", hex(&lines[..1])));
    }
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    qselect(&mut app, QSelectMsg::SetTarget(QSelectTarget::Set));
    qselect(&mut app, QSelectMsg::SetSetName("door".into()));
    assert!(quick_select_shows(&app, "Doorframes"));
    assert!(
        !quick_select_shows(&app, "Walls"),
        "only the names that start so"
    );
    let messages = quick_select_view_messages(&app, "Doors");
    assert!(messages.iter().any(|message| matches!(
        message,
        Message::QSelect(QSelectMsg::SetSetName(name)) if name == "Doors"
    )));
}

#[test]
fn no_target_row_for_another_command() {
    let (mut app, lines, _) = drawing();
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    let _ = app.run_command_line("MOVE");
    let _ = app.run_command_line("'QSELECT");
    assert!(app.selection_ui.transparent_select.is_some());
    assert!(!quick_select_shows(&app, "Target"));
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    qselect(&mut app, QSelectMsg::SetTarget(QSelectTarget::Set));
    qselect(&mut app, QSelectMsg::SetSetName("S".into()));
    let task = app.update(Message::QSelect(QSelectMsg::Apply));
    app.drive_headless_task(task).unwrap();
    assert!(
        members(&app, "S").is_none(),
        "no set: the lines went to MOVE"
    );
    assert_eq!(selected(&app), lines);
}

#[test]
fn no_target_row_for_a_block_dialog() {
    let (mut app, _, _) = drawing();
    app.block_dialogs.block_definition = Some(
        crate::ui::window::block_definition::BlockDefinitionState::new(
            vec!["B".to_string()],
            Vec::new(),
            0,
            4,
        ),
    );
    qselect(&mut app, QSelectMsg::Open);
    assert!(!quick_select_shows(&app, "Target"));
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    qselect(&mut app, QSelectMsg::SetTarget(QSelectTarget::Set));
    qselect(&mut app, QSelectMsg::SetSetName("S".into()));
    qselect(&mut app, QSelectMsg::Apply);
    assert!(
        members(&app, "S").is_none(),
        "the lines went to the block dialog"
    );
}

fn filter_view_messages(app: &OpenCADStudio, click: &str) -> Vec<Message> {
    let _one = crate::headless_ui_lock();
    let state = app.dialogs.filter_dialog.as_ref().expect("FILTER is open");
    let mut ui = iced_test::simulator(app.filter_tool_content(state, iced::Vector::ZERO));
    ui.click(click)
        .unwrap_or_else(|_| panic!("{click:?} is shown"));
    ui.into_messages().collect()
}

fn filter_applies(messages: &[Message]) -> bool {
    messages
        .iter()
        .any(|message| matches!(message, Message::FilterDialog(FilterMsg::Apply)))
}

#[test]
fn filter_select_is_off_while_the_set_is_refused_and_on_otherwise() {
    let (mut app, _, _) = drawing();
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    qselect(&mut app, QSelectMsg::Advanced);
    filter(&mut app, FilterMsg::Target(QSelectTarget::Set));
    filter(&mut app, FilterMsg::SetName("Doors".into()));
    filter(&mut app, FilterMsg::Result(QSelectResult::Add));
    let refusal = "NAMEDSEL: no selection set named 'Doors'.";
    assert!(
        !filter_applies(&filter_view_messages(&app, refusal)),
        "off: no such set"
    );
    filter(&mut app, FilterMsg::Result(QSelectResult::New));
    assert!(
        filter_applies(&filter_view_messages(&app, "Save 2 as Doors")),
        "on"
    );
}

#[test]
fn filter_select_is_off_with_no_matches() {
    let mut app = new_app();
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(EntityType::Circle(
        document::entities::Circle::from_center_radius(Vector3::new(0.0, 0.0, 0.0), 1.0),
    ));
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetType(Some("Circle".into())));
    qselect(&mut app, QSelectMsg::SetMode(QSelectMode::Exclude));
    qselect(&mut app, QSelectMsg::Advanced);
    filter(&mut app, FilterMsg::Target(QSelectTarget::Set));
    filter(&mut app, FilterMsg::SetName("S".into()));
    assert!(!filter_applies(&filter_view_messages(&app, "Save 0 as S")));
}

#[test]
fn filter_shows_the_name_box_and_suggestions_only_for_a_set() {
    let (mut app, lines, _) = drawing();
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE Doors {}", hex(&lines[..1])));
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    qselect(&mut app, QSelectMsg::Advanced);
    filter(&mut app, FilterMsg::SetName("Do".into()));
    assert!(
        !filter_shows(&app, "Doors"),
        "no suggestions for the selection"
    );
    filter(&mut app, FilterMsg::Target(QSelectTarget::Set));
    assert!(filter_shows(&app, "Doors"));
}

#[test]
fn quick_select_asks_for_a_value_before_naming_the_set() {
    let (mut app, _, _) = drawing();
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    let layer = app
        .dialogs.qselect
        .as_ref()
        .unwrap()
        .available_properties
        .iter()
        .find(|property| property.field == "layer")
        .cloned()
        .expect("a layer property");
    qselect(&mut app, QSelectMsg::SetProperty(Some(layer)));
    qselect(&mut app, QSelectMsg::SetValue(String::new()));
    qselect(&mut app, QSelectMsg::SetTarget(QSelectTarget::Set));
    qselect(&mut app, QSelectMsg::SetSetName("Doors".into()));
    assert!(quick_select_shows(&app, "Choose a value first"));
}

#[test]
fn filter_for_another_command_sends_the_matches_to_it_not_to_a_set() {
    let (mut app, lines, _) = drawing();
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    let _ = app.run_command_line("MOVE");
    let _ = app.run_command_line("'QSELECT");
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    qselect(&mut app, QSelectMsg::Advanced);
    assert!(app.selection_ui.transparent_select.is_some(), "FILTER works for MOVE");
    assert!(!filter_shows(&app, "Target"));
    filter(&mut app, FilterMsg::Target(QSelectTarget::Set));
    filter(&mut app, FilterMsg::SetName("S".into()));
    let task = app.update(Message::FilterDialog(FilterMsg::Apply));
    app.drive_headless_task(task).unwrap();
    assert!(
        members(&app, "S").is_none(),
        "no set: the lines went to MOVE"
    );
    assert_eq!(selected(&app), lines);
}

#[test]
fn filter_for_a_layer_filter_shows_no_target_row() {
    use crate::filter::{Condition, Filter, Item, Match};
    let (mut app, _, _) = drawing();
    app.filter_open_layers(
        "Walls".into(),
        Filter {
            root: Match::All,
            items: vec![Item::Condition(Condition::default())],
        },
    );
    filter(&mut app, FilterMsg::Target(QSelectTarget::Set));
    filter(&mut app, FilterMsg::SetName("S".into()));
    assert!(app
        .dialogs.filter_dialog
        .as_ref()
        .is_some_and(|state| state.layer_filter.is_some()));
    assert!(!filter_shows(&app, "Target"));
}

#[test]
fn the_set_option_reads_selection_set() {
    let (mut app, _, _) = drawing();
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    assert!(quick_select_shows(&app, "Selection set"));
    qselect(&mut app, QSelectMsg::Advanced);
    assert!(filter_shows(&app, "Selection set"));
}
