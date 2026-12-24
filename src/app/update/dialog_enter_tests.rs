//! Enter in a dialog presses its default button, the highlighted one, as the
//! dialog shows it at that moment.

use super::Message;
use crate::app::{ModalKind, OpenCADStudio};
use crate::ui::messages::OsWindowMsg;
use crate::ui::style::form::{
    dialog_button, enter_answer, on_enter, on_enter_first, on_enter_maybe,
};
use crate::ui::window::shortcuts::ShortcutMsg;

/// The message Enter sends in dialog `kind`, as text.
fn answer(app: &OpenCADStudio, kind: ModalKind) -> Option<String> {
    app.dialog_enter_answer(kind).map(|m| format!("{m:?}"))
}

/// An app with the dialog of `command` open, which has the keyboard.
fn with_dialog(command: &str, kind: ModalKind) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(&format!(r#"{{"op":"run","cmd":"{command}"}}"#));
    let _ = app.update_root(Message::Noop);
    assert!(app.dialog_open(kind), "{command} opened no {kind:?}");
    app
}

fn press_enter(app: &mut OpenCADStudio) {
    let _ = app.update_root(Message::Shortcut(ShortcutMsg::Pressed("ENTER".into())));
}

/// `Message` has no equality: compare what it prints.
fn text(answer: Option<Message>) -> Option<String> {
    answer.map(|m| format!("{m:?}"))
}

#[test]
fn enter_is_the_highlighted_button_of_each_dialog() {
    use ModalKind::*;
    let cases = [
        ("UNITS", DrawingUnits, "DrawingUnits(Apply)"),
        ("PTYPE", PointStyle, "PointStyle(Ok)"),
        ("DSETTINGS", DraftingSettings, "Drafting(SettingsOk)"),
        ("OPTIONS", Options, "Options(Ok)"),
        ("RENAME", Rename, "Rename(Ok)"),
        ("DWGPROPS", DrawingProperties, "DwgProps(Ok)"),
        ("BLOCK", BlockDefinition, "BlockDef(Apply)"),
        ("WBLOCK", WriteBlock, "Wblock(Apply)"),
        ("PLOT", Plot, "Plot(Dlg(Commit))"),
        (
            "SELECTSIMILAR SETTINGS",
            SelectSimilarSettings,
            "SelectSimilarSettings(Ok)",
        ),
    ];
    let wrong: Vec<String> = cases
        .into_iter()
        .filter_map(|(command, kind, expected)| {
            let got = answer(&with_dialog(command, kind), kind);
            (got.as_deref() != Some(expected)).then(|| format!("{command}: {got:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn enter_in_a_dialog_applies_and_closes_it() {
    let mut app = with_dialog("PTYPE", ModalKind::PointStyle);
    let _ = app.update_root(Message::ToolWindow(
        ModalKind::PointStyle,
        Box::new(Message::PointStyle(
            crate::ui::messages::PointStyleMsg::SetMode(3),
        )),
    ));
    press_enter(&mut app);
    assert!(!app.dialog_open(ModalKind::PointStyle));
    let header = &app.tabs[app.active_tab].scene.session.document.header;
    assert_eq!(header.point_display_mode, 3);
}

/// These highlight a button that is no answer to the dialog, or one with an
/// effect the user must choose: Enter leaves the dialog as it is.
#[test]
fn enter_does_nothing_in_a_dialog_without_a_safe_answer() {
    let mut app = OpenCADStudio::new_for_test();
    for kind in [
        ModalKind::About,
        ModalKind::DonationPrompt,
        ModalKind::ExternalChange,
        ModalKind::AssocPrompt,
        ModalKind::LayerDeleteWarning,
        ModalKind::ConversionLoss,
        ModalKind::XrefHelp,
    ] {
        assert_eq!(answer(&app, kind), None, "{kind:?}");
    }
    app.active_modal = Some(ModalKind::About);
    let _ = app.update_root(Message::Noop);
    press_enter(&mut app);
    assert!(app.dialog_open(ModalKind::About));
}

#[test]
fn enter_is_the_accented_button_of_a_style_managers_bar() {
    let app = OpenCADStudio::new_for_test();
    assert_eq!(
        answer(&app, ModalKind::ScaleManager).as_deref(),
        Some("ScaleManager(Ok)")
    );
}

/// The question is laid out above the dialog's own OK, so it is built first.
#[test]
fn enter_answers_the_attribute_editors_question_and_not_its_ok() {
    let mut app = OpenCADStudio::new_for_test();
    let kind = ModalKind::AttributeEditor;
    assert_eq!(answer(&app, kind).as_deref(), Some("Attr(EditorOk)"));
    app.attribute_editor.attr_editor_asking = true;
    assert_eq!(
        answer(&app, kind).as_deref(),
        Some("Attr(EditorAnswer(Save))")
    );
}

/// A question over a dialog covers its OK: Enter never presses that OK, and
/// does not reset or discard anything.
#[test]
fn enter_does_not_reach_a_button_under_a_question() {
    let mut app = with_dialog("OPTIONS", ModalKind::Options);
    app.options_dialog.options_restore_confirm = true;
    assert_eq!(answer(&app, ModalKind::Options), None);

    let mut app = with_dialog("DSETTINGS", ModalKind::DraftingSettings);
    app.drafting_settings.drafting_settings_close_confirm = true;
    assert_eq!(
        answer(&app, ModalKind::DraftingSettings).as_deref(),
        Some("Drafting(SettingsCloseKeep)")
    );

    let mut app = OpenCADStudio::new_for_test();
    let enter = |app: &OpenCADStudio, kind| answer(app, kind).unwrap_or_default();
    assert_eq!(enter(&app, ModalKind::Aliases), "Alias(EditorApplyExit)");
    app.alias_editor.alias_reset_confirm = true;
    app.shortcut_editor.shortcut_reset_confirm = true;
    assert_eq!(enter(&app, ModalKind::Aliases), "");
    assert_eq!(enter(&app, ModalKind::Shortcuts), "");
    app.alias_editor.alias_reset_confirm = false;
    app.shortcut_editor.shortcut_reset_confirm = false;
    app.alias_editor.alias_close_confirm = true;
    app.shortcut_editor.shortcut_close_confirm = true;
    assert_eq!(enter(&app, ModalKind::Aliases), "Alias(EditorCloseKeep)");
    assert_eq!(
        enter(&app, ModalKind::Shortcuts),
        "Shortcut(EditorCloseKeep)"
    );
}

#[test]
fn enter_answers_no_to_a_question_whose_default_is_no() {
    let mut app = with_dialog("BLOCK", ModalKind::BlockDefinition);
    app.block_dialogs
        .block_definition
        .as_mut()
        .unwrap()
        .confirm_redefine = Some("A".into());
    assert_eq!(
        answer(&app, ModalKind::BlockDefinition).as_deref(),
        Some("BlockDef(ConfirmRedefine(false))")
    );
}

/// A disabled default button takes Enter and does nothing with it.
#[test]
fn enter_presses_no_button_below_a_disabled_one() {
    let ok = || Message::CloseModal;
    let close = Some("CloseModal".to_string());
    assert_eq!(text(enter_answer(|| on_enter(ok()))), close);
    assert_eq!(text(enter_answer(|| on_enter_maybe(None))), None);
    // A card is built after the dialog it covers.
    let covered = enter_answer(|| {
        on_enter(ok());
        on_enter_maybe(None)
    });
    assert_eq!(text(covered), None);
    let card = enter_answer(|| {
        on_enter(Message::Noop);
        on_enter(ok())
    });
    assert_eq!(text(card), close);
    // A question outranks the buttons built after it.
    let question = enter_answer(|| {
        on_enter_first(ok());
        on_enter(Message::Noop)
    });
    assert_eq!(text(question), close);
    // A button drawn outside a question is not an answer to the next one.
    on_enter(ok());
    assert_eq!(text(enter_answer(|| ())), None);
}

#[test]
fn only_the_primary_dialog_button_is_the_default() {
    let build = |primary| enter_answer(move || drop(dialog_button("OK", Message::Noop, primary)));
    assert_eq!(text(build(true)).as_deref(), Some("Noop"));
    assert_eq!(text(build(false)), None);
}

/// The Enter that ran the command is still down when the dialog's window
/// opens: its repeats must not answer the dialog.
#[test]
fn a_held_enter_does_not_answer_a_dialog_window() {
    use iced::keyboard::{
        key::{Named, NativeCode, Physical},
        Event, Key, Location, Modifiers,
    };
    let window = iced::window::Id::unique();
    let enter = |repeat| {
        let event = iced::Event::Keyboard(Event::KeyPressed {
            key: Key::Named(Named::Enter),
            modified_key: Key::Named(Named::Enter),
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: Location::Standard,
            modifiers: Modifiers::empty(),
            text: Some("\r".into()),
            repeat,
        });
        crate::app::view::window_event_with_context(
            event,
            iced::event::Status::Ignored,
            window,
            false,
        )
    };
    assert!(matches!(
        enter(false),
        Some(Message::OsWindow(OsWindowMsg::Key(id, key))) if id == window && key == "ENTER"
    ));
    assert!(enter(true).is_none());
}
