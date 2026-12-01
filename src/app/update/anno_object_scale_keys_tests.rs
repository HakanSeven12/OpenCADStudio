//! The arrow keys in the Annotation Object Scale list.
use super::Message;
use crate::app::{ModalKind, OpenCADStudio};
use crate::ui::style::anno_object_scale::{AnnoObjectMsg, State};
use crate::ui::window::shortcuts::ShortcutMsg;
use document::types::Handle;

/// The dialog open on one object with five scales, the first one picked.
fn opened() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let names: Vec<String> = ["1:1", "1:2", "1:5", "1:10", "1:20"]
        .map(String::from)
        .to_vec();
    app.anno_scale.anno_object_scale = State {
        staged: vec![(Handle::new(0x100), names.clone())],
        order: names,
        ..State::default()
    };
    app.active_modal = Some(ModalKind::AnnoObjectScale);
    let _ = app.update(Message::AnnoObject(AnnoObjectMsg::ScaleSelect(
        "1:1".into(),
    )));
    app
}

fn key(app: &mut OpenCADStudio, name: &str) {
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed(name.into())));
}

fn selected(app: &OpenCADStudio) -> Vec<String> {
    app.anno_scale.anno_object_scale.selected_listed()
}

#[test]
fn up_and_down_select_the_scale_above_or_below_alone() {
    let mut app = opened();
    key(&mut app, "ARROWDOWN");
    assert_eq!(selected(&app), ["1:2"]);
    key(&mut app, "ARROWDOWN");
    assert_eq!(selected(&app), ["1:5"]);
    key(&mut app, "ARROWUP");
    assert_eq!(selected(&app), ["1:2"]);
    assert_eq!(
        app.active_modal,
        Some(ModalKind::AnnoObjectScale),
        "the keys do not close it"
    );
}

#[test]
fn the_arrows_stop_at_the_first_and_the_last_scale() {
    let mut app = opened();
    key(&mut app, "ARROWDOWN");
    key(&mut app, "ARROWUP");
    key(&mut app, "ARROWUP");
    assert_eq!(selected(&app), ["1:1"]);
    let _ = app.update(Message::AnnoObject(AnnoObjectMsg::ScaleSelect(
        "1:10".into(),
    )));
    key(&mut app, "ARROWDOWN");
    assert_eq!(selected(&app), ["1:20"]);
    key(&mut app, "ARROWDOWN");
    assert_eq!(selected(&app), ["1:20"]);
}

#[test]
fn shift_extends_the_selection_from_the_anchor_and_back() {
    let mut app = opened();
    let _ = app.update(Message::AnnoObject(AnnoObjectMsg::ScaleSelect(
        "1:5".into(),
    )));
    key(&mut app, "SHIFT+ARROWDOWN");
    key(&mut app, "SHIFT+ARROWDOWN");
    assert_eq!(selected(&app), ["1:5", "1:10", "1:20"]);
    key(&mut app, "SHIFT+ARROWUP");
    assert_eq!(selected(&app), ["1:5", "1:10"], "back toward the anchor");
    key(&mut app, "SHIFT+ARROWUP");
    key(&mut app, "SHIFT+ARROWUP");
    assert_eq!(
        selected(&app),
        ["1:2", "1:5"],
        "past the anchor, the other way"
    );
    key(&mut app, "ARROWDOWN");
    assert_eq!(
        selected(&app),
        ["1:5"],
        "a plain arrow selects one scale again"
    );
}

#[test]
fn a_frame_arrow_with_shift_extends_too() {
    use crate::ui::messages::ArrowKey;
    let mut app = opened();
    let _ = app.update(Message::ArrowKeyPressed {
        direction: ArrowKey::Down,
        shortcut: String::new(),
        extend_selection: true,
    });
    assert_eq!(selected(&app), ["1:1", "1:2"]);
}

#[test]
fn the_arrows_wait_while_the_add_list_is_open() {
    let mut app = opened();
    let _ = app.update(Message::AnnoObject(AnnoObjectMsg::ScaleAdd));
    key(&mut app, "ARROWDOWN");
    assert_eq!(selected(&app), ["1:1"]);
    let _ = app.update(Message::AnnoObject(AnnoObjectMsg::ScaleAddCancel));
    key(&mut app, "ARROWDOWN");
    assert_eq!(selected(&app), ["1:2"]);
}

#[test]
fn the_list_scrolls_only_when_the_scale_leaves_the_view() {
    use crate::ui::list_keys::ListView;
    let mut app = opened();
    // Rows 22 tall with 1 between, showing three and a bit.
    let _ = app.update(Message::AnnoObject(AnnoObjectMsg::ListScrolled(ListView {
        offset: 0.0,
        height: 75.0,
        content: 5.0 * 23.0 - 1.0,
    })));
    let offset = |app: &OpenCADStudio| app.anno_scale.anno_object_scale.list_view.unwrap().offset;
    key(&mut app, "ARROWDOWN");
    key(&mut app, "ARROWDOWN");
    assert_eq!(offset(&app), 0.0, "1:5 is in view");
    key(&mut app, "ARROWDOWN");
    assert_eq!(offset(&app), 16.0, "just far enough for 1:10");
}
