use super::*;
use crate::ui::messages::HistoryMsg;
use crate::ui::window::purge::{LAYERS, REGAPPS};
use document::tables::AppId;

fn dialog(state: &State) -> iced_test::Simulator<'_, Message> {
    iced_test::Simulator::with_size(
        iced::Settings::default(),
        iced::Size::new(700.0, 420.0),
        crate::ui::window::purge::view(state, crate::ui::modal::ModalSizing::FILL),
    )
}

fn click_button(app: &mut OpenCADStudio, label: &str) {
    let message = {
        let mut ui = dialog(app.dialogs.purge_dialog.as_ref().unwrap());
        ui.click(label).unwrap();
        ui.into_messages()
            .find(|msg| {
                matches!(
                    msg,
                    Message::Purge(PurgeMsg::PurgeChecked | PurgeMsg::PurgeAll)
                )
            })
            .expect("enabled purge button")
    };
    let _ = app.update(message);
}

#[test]
fn purge_dialog_only_builds_nearby_rows_and_clamps_after_removal() {
    let _guard = crate::headless_ui_lock();
    let mut names: [Vec<String>; KINDS] = Default::default();
    names[LAYERS].push("SPARE_LAYER".into());
    names[REGAPPS] = (0..10_000).map(|n| format!("APP_{n:04}")).collect();
    let mut state = State::new(names, true, 0.0);
    {
        let mut ui = dialog(&state);
        assert!(ui.find("SPARE_LAYER").is_ok());
        assert!(ui.find("APP_0000").is_ok());
        assert!(ui.find("APP_5000").is_err());
        assert!(ui.find("APP_9999").is_err());
    }
    state.offset = 120_000.0;
    {
        let mut ui = dialog(&state);
        assert!(ui.find("APP_5000").is_ok());
        assert!(ui.find("APP_0000").is_err());
        assert!(ui.find("APP_9999").is_err());
    }
    state.offset = 240_000.0;
    {
        let mut ui = dialog(&state);
        assert!(ui.find("SPARE_LAYER").is_err());
        assert!(ui.find("APP_9999").is_ok());
    }
    let mut remaining: [Vec<String>; KINDS] = Default::default();
    remaining[LAYERS].push("SPARE_LAYER".into());
    let shorter = State::new(remaining, true, state.offset);
    assert!(dialog(&shorter).find("SPARE_LAYER").is_ok());
}

#[test]
fn purge_dialog_checked_and_all_keep_their_selection_and_undo_steps() {
    let _guard = crate::headless_ui_lock();
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    for n in 0..1024 {
        let mut record = AppId::new(format!("UNUSED_{n:04}"));
        record.handle = doc.allocate_handle();
        doc.app_ids.add(record).unwrap();
    }
    let original = doc.app_ids.clone();
    let _ = app.dispatch_command("PURGE");
    let _ = app.on_purge_dialog(PurgeMsg::Nested(false));
    let _ = app.on_purge_dialog(PurgeMsg::Scrolled(24_576.0));
    let _ = app.on_purge_dialog(PurgeMsg::Item(REGAPPS, 1023));
    let _ = app.on_purge_dialog(PurgeMsg::Scrolled(0.0));
    click_button(&mut app, &crate::tr!("purge-dialog", "purge-checked"));
    let current = &app.tabs[i].scene.session.document.app_ids;
    assert!(current
        .iter()
        .eq(original.iter().filter(|a| a.name != "UNUSED_1023")));
    let refreshed = app.dialogs.purge_dialog.as_ref().unwrap();
    assert!(!refreshed.nested);
    assert!(refreshed.items[REGAPPS].iter().all(|(_, ticked)| !ticked));
    let _ = app.update(Message::CloseModal);
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(app.tabs[i].scene.session.document.app_ids, original);

    let _ = app.dispatch_command("PURGE");
    click_button(&mut app, &crate::tr!("purge-dialog", "purge-all"));
    let after = app.tabs[i].scene.session.document.app_ids.clone();
    assert_eq!(after.len() + 1024, original.len());
    assert!(after.contains("ACAD"));
    assert!(app.dialogs.purge_dialog.as_ref().unwrap().items[REGAPPS].is_empty());
    let _ = app.update(Message::CloseModal);
    let _ = app.update(Message::History(HistoryMsg::Undo));
    assert_eq!(app.tabs[i].scene.session.document.app_ids, original);
    let _ = app.update(Message::History(HistoryMsg::Redo));
    assert_eq!(app.tabs[i].scene.session.document.app_ids, after);
}
