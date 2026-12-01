//! The Selection Sets palette's Unhide and Unisolate.

use crate::app::{Message, OpenCADStudio};
use crate::scene::NamedSelectionVisibility as Visibility;
use crate::ui::window::named_selections::NamedSelectionsMsg as Msg;
use document::entities::Line;
use document::types::Vector3;
use document::{EntityType, Handle};

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

/// `count` lines in the current space; line `n` runs from (0, 5n) to (10, 5n).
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

fn send(app: &mut OpenCADStudio, msg: Msg) {
    let _ = app.update(Message::NamedSelections(msg));
}

fn pick(app: &mut OpenCADStudio, name: &str) {
    send(
        app,
        Msg::Pick {
            name: name.to_string(),
            add: false,
        },
    );
}

fn hidden(app: &OpenCADStudio, handle: Handle) -> bool {
    app.tabs[app.active_tab]
        .scene
        .entity_temporarily_hidden(handle)
}

fn state(app: &OpenCADStudio) -> Visibility {
    app.palettes.named_selections.picked_visibility
}

/// Four lines; set A holds 0 and 1, set B holds 2 and 3; the palette is open.
fn two_sets() -> (OpenCADStudio, Vec<Handle>) {
    let mut app = new_app();
    let lines = add_lines(&mut app, 4);
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE A {}", hex(&lines[..2])));
    let _ = app.dispatch_command(&format!("NAMEDSEL SAVE B {}", hex(&lines[2..])));
    let _ = app.dispatch_command("NAMEDSELOPEN");
    (app, lines)
}

#[test]
fn hide_then_unhide_shows_only_the_picked_set() {
    let (mut app, lines) = two_sets();
    pick(&mut app, "A");
    send(&mut app, Msg::Hide);
    pick(&mut app, "B");
    send(&mut app, Msg::Hide);
    pick(&mut app, "A");
    assert_eq!(state(&app), Visibility::Hidden);
    send(&mut app, Msg::Unhide);
    assert!(
        !hidden(&app, lines[0]) && !hidden(&app, lines[1]),
        "A shows"
    );
    assert!(
        hidden(&app, lines[2]) && hidden(&app, lines[3]),
        "B stays hidden"
    );
}

#[test]
fn the_state_follows_hide_and_unhide() {
    let (mut app, _) = two_sets();
    pick(&mut app, "A");
    assert_eq!(state(&app), Visibility::Shown);
    send(&mut app, Msg::Hide);
    assert_eq!(state(&app), Visibility::Hidden);
    send(&mut app, Msg::Unhide);
    assert_eq!(state(&app), Visibility::Shown);
}

#[test]
fn isolate_then_unisolate_ends_the_isolation() {
    let (mut app, lines) = two_sets();
    pick(&mut app, "A");
    send(&mut app, Msg::Isolate);
    assert_eq!(state(&app), Visibility::Isolated);
    assert!(hidden(&app, lines[2]));
    send(&mut app, Msg::Unisolate);
    assert_eq!(state(&app), Visibility::Shown);
    let i = app.active_tab;
    assert!(!app.tabs[i]
        .scene
        .session
        .visibility
        .object_isolation
        .is_active());
    assert!(!hidden(&app, lines[2]));
}

#[test]
fn a_hide_at_the_command_line_reads_hidden() {
    let (mut app, lines) = two_sets();
    pick(&mut app, "A");
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(lines[0], false);
    app.tabs[i].scene.select_entity(lines[1], false);
    let _ = app.run_command_line("HIDEOBJECTS");
    let _ = app.update(Message::Noop);
    assert_eq!(state(&app), Visibility::Hidden);
}

#[test]
fn a_pick_of_another_set_shows_that_sets_state() {
    let (mut app, _) = two_sets();
    pick(&mut app, "A");
    send(&mut app, Msg::Hide);
    pick(&mut app, "B");
    assert_eq!(state(&app), Visibility::Shown);
    pick(&mut app, "A");
    assert_eq!(state(&app), Visibility::Hidden);
}

#[test]
fn the_state_follows_a_tab_and_a_space_switch() {
    let (mut app, _) = two_sets();
    pick(&mut app, "A");
    send(&mut app, Msg::Hide);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene
        .session
        .document
        .add_layout("Sheet")
        .expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let _ = app.update(Message::Noop);
    assert_eq!(state(&app), Visibility::Shown, "no member in this space");
    app.tabs[i].scene.set_current_layout("Model".to_string());
    let _ = app.update(Message::Noop);
    assert_eq!(state(&app), Visibility::Hidden);
    app.push_test_document();
    let second = app.tabs.len() - 1;
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::Switch(second)));
    assert_eq!(
        state(&app),
        Visibility::Shown,
        "nothing is picked in the other drawing"
    );
}

#[test]
fn unhide_while_revealing_shows_the_members_unfaded() {
    let (mut app, lines) = two_sets();
    pick(&mut app, "A");
    send(&mut app, Msg::ShowHidden(true));
    send(&mut app, Msg::Hide);
    assert_eq!(state(&app), Visibility::Hidden);
    let i = app.active_tab;
    let revealed = app.tabs[i].scene.session.visibility.revealed.clone();
    send(&mut app, Msg::Unhide);
    let scene = &app.tabs[i].scene;
    assert!(!scene.state_hides(lines[0]) && !scene.state_hides(lines[1]));
    assert_eq!(
        scene.session.visibility.revealed, revealed,
        "the reveal is as it was"
    );
}

#[test]
fn unhide_does_not_mark_the_drawing_modified() {
    let (mut app, _) = two_sets();
    pick(&mut app, "A");
    send(&mut app, Msg::Hide);
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    send(&mut app, Msg::Unhide);
    assert!(!app.tabs[i].dirty);
}

fn chrome() -> crate::ui::dock::Chrome {
    crate::ui::dock::Chrome {
        auto_collapse: false,
        floating: false,
        title_hovered: false,
    }
}

/// The palette messages a click on `label` sends.
fn clicked(app: &OpenCADStudio, label: &str) -> Vec<Msg> {
    let _one = crate::headless_ui_lock();
    let view = crate::ui::window::named_selections::view(&app.palettes.named_selections, 280.0, chrome());
    let mut ui = iced_test::simulator(view);
    ui.click(label)
        .unwrap_or_else(|_| panic!("{label:?} is shown"));
    ui.into_messages()
        .filter_map(|message| match message {
            Message::NamedSelections(msg) => Some(msg),
            _ => None,
        })
        .collect()
}

fn shows(app: &OpenCADStudio, label: &str) -> bool {
    let _one = crate::headless_ui_lock();
    let view = crate::ui::window::named_selections::view(&app.palettes.named_selections, 280.0, chrome());
    let mut ui = iced_test::simulator(view);
    ui.find(label).is_ok()
}

#[test]
fn the_hide_button_reads_unhide_for_a_hidden_set_and_sends_unhide() {
    let (mut app, _) = two_sets();
    pick(&mut app, "A");
    send(&mut app, Msg::Hide);
    assert!(!shows(&app, "Hide"));
    assert!(matches!(clicked(&app, "Unhide").as_slice(), [Msg::Unhide]));
}

#[test]
fn the_isolate_button_reads_unisolate_for_an_isolated_set_and_sends_unisolate() {
    let (mut app, _) = two_sets();
    pick(&mut app, "A");
    send(&mut app, Msg::Isolate);
    assert!(!shows(&app, "Isolate"));
    assert!(matches!(
        clicked(&app, "Unisolate").as_slice(),
        [Msg::Unisolate]
    ));
}

#[test]
fn a_shown_set_keeps_hide_and_isolate() {
    let (mut app, _) = two_sets();
    pick(&mut app, "A");
    assert!(matches!(clicked(&app, "Hide").as_slice(), [Msg::Hide]));
    assert!(matches!(
        clicked(&app, "Isolate").as_slice(),
        [Msg::Isolate]
    ));
    assert!(!shows(&app, "Unhide") && !shows(&app, "Unisolate"));
}

#[test]
fn undo_and_redo_after_unhide_keep_each_step() {
    let (mut app, lines) = two_sets();
    pick(&mut app, "A");
    send(&mut app, Msg::Hide);
    pick(&mut app, "B");
    send(&mut app, Msg::Hide);
    pick(&mut app, "A");
    send(&mut app, Msg::Unhide);
    let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
    assert!(
        hidden(&app, lines[0]) && hidden(&app, lines[2]),
        "the undo takes back the Unhide only"
    );
    let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Redo));
    assert!(
        !hidden(&app, lines[0]) && hidden(&app, lines[2]),
        "the redo makes the Unhide again"
    );
}

/// Line 1 of set A on a new layer `name` with the flags `flags`.
fn second_member_on_layer(
    app: &mut OpenCADStudio,
    lines: &[Handle],
    name: &str,
    flags: impl FnOnce(&mut document::tables::Layer),
) {
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let mut layer = document::tables::Layer::new(name);
    flags(&mut layer);
    let _ = scene.session.document.layers.add(layer);
    scene
        .session
        .document
        .get_entity_mut(lines[1])
        .unwrap()
        .common_mut()
        .layer = name.to_string();
    scene.bump_geometry();
}

#[test]
fn a_member_on_a_locked_layer_does_not_stop_unhide() {
    let (mut app, lines) = two_sets();
    app.set_pick_locked(false);
    second_member_on_layer(&mut app, &lines, "LOCKED", |l| l.flags.locked = true);
    pick(&mut app, "A");
    send(&mut app, Msg::Hide);
    assert!(hidden(&app, lines[0]));
    assert_eq!(
        state(&app),
        Visibility::Hidden,
        "Hide has nothing left to hide"
    );
    send(&mut app, Msg::Unhide);
    assert!(!hidden(&app, lines[0]));
    assert_eq!(state(&app), Visibility::Shown);
}

#[test]
fn a_member_on_an_off_layer_does_not_stop_unhide() {
    let (mut app, lines) = two_sets();
    second_member_on_layer(&mut app, &lines, "OFF", |l| l.flags.off = true);
    pick(&mut app, "A");
    send(&mut app, Msg::Hide);
    assert_eq!(state(&app), Visibility::Hidden);
}

#[test]
fn a_set_with_no_member_hidden_by_hide_reads_shown() {
    let (mut app, lines) = two_sets();
    second_member_on_layer(&mut app, &lines, "OFF", |l| l.flags.off = true);
    pick(&mut app, "A");
    assert_eq!(state(&app), Visibility::Shown, "nothing for Unhide to show");
}

#[test]
fn save_under_an_existing_name_shows_that_sets_state() {
    let (mut app, _) = two_sets();
    pick(&mut app, "A");
    send(&mut app, Msg::Hide);
    assert_eq!(state(&app), Visibility::Hidden);
    send(&mut app, Msg::SaveStart);
    send(&mut app, Msg::SaveName("B".into()));
    send(&mut app, Msg::SaveSubmit);
    assert_eq!(app.palettes.named_selections.picked.as_deref(), Some("B"));
    assert_eq!(state(&app), Visibility::Shown, "B's state, not A's");
}
