//! Escape in a dialog closes the question or short form open in it first;
//! the next Escape closes the dialog.

use super::Message;
use crate::app::{ModalKind, OpenCADStudio};
use crate::ui::style::form::{escape_answer, on_escape_first};
use crate::ui::window::shortcuts::ShortcutMsg;

/// The message Escape sends in dialog `kind`, as text (`Message` has no
/// equality). `None`: Escape closes the dialog.
fn answer(app: &OpenCADStudio, kind: ModalKind) -> Option<String> {
    app.dialog_escape_answer(kind).map(|m| format!("{m:?}"))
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

fn press_escape(app: &mut OpenCADStudio) {
    let _ = app.update_root(Message::Shortcut(ShortcutMsg::Pressed("ESCAPE".into())));
}

#[test]
fn escape_closes_the_dialog_when_no_question_is_open() {
    for (command, kind) in [
        ("OPTIONS", ModalKind::Options),
        ("DSETTINGS", ModalKind::DraftingSettings),
        ("TABLESTYLE", ModalKind::TableStyle),
    ] {
        let app = with_dialog(command, kind);
        assert_eq!(answer(&app, kind), None, "{command}");
    }
    let app = OpenCADStudio::new_for_test();
    for kind in [ModalKind::AttributeEditor, ModalKind::ScaleManager] {
        assert_eq!(answer(&app, kind), None, "{kind:?}");
    }
}

#[test]
fn escape_is_the_cancel_of_the_question_open_in_a_dialog() {
    let mut app = with_dialog("OPTIONS", ModalKind::Options);
    app.options_dialog.options_restore_confirm = true;
    assert_eq!(
        answer(&app, ModalKind::Options).as_deref(),
        Some("Options(RestoreDeny)")
    );

    let mut app = OpenCADStudio::new_for_test();
    app.attribute_editor.attr_editor_asking = true;
    assert_eq!(
        answer(&app, ModalKind::AttributeEditor).as_deref(),
        Some("Attr(EditorAnswer(Stay))"),
        "Escape stays on the block"
    );

    // The keys and aliases pages of Customize.
    let mut app = with_dialog("ALIASEDIT", ModalKind::Cui);
    app.alias_editor.alias_reset_confirm = true;
    assert_eq!(
        answer(&app, ModalKind::Cui).as_deref(),
        Some("Alias(EditorResetDeny)")
    );
    let mut app = with_dialog("SHORTCUTS", ModalKind::Cui);
    app.shortcut_editor.shortcut_reset_confirm = true;
    assert_eq!(
        answer(&app, ModalKind::Cui).as_deref(),
        Some("Shortcut(EditorResetDeny)")
    );

    // Built from its state: SCALELISTEDIT changes the drawing as it opens,
    // with no undo step, which the undo guard of the tests refuses.
    let mut app = OpenCADStudio::new_for_test();
    app.scale_list.scale_reset_asking = true;
    assert_eq!(
        answer(&app, ModalKind::ScaleManager).as_deref(),
        Some("ScaleManager(ResetChoice(3))"),
        "the reset question's Cancel"
    );
    app.scale_list.scale_reset_asking = false;
    app.scale_list.scale_delete_asking = true;
    assert_eq!(
        answer(&app, ModalKind::ScaleManager).as_deref(),
        Some("ScaleManager(DeleteChoice(false))"),
        "the delete question's No"
    );
}

/// The delete question of Manage Cell Styles sits on the manage card: Escape
/// answers the question, not the card under it.
#[test]
fn escape_answers_the_delete_question_on_a_card_first() {
    use crate::ui::style::tablestyle::TsCellMsg;
    let mut app = with_dialog("TABLESTYLE", ModalKind::TableStyle);
    let _ = app.update_root(Message::TableStyleCells(TsCellMsg::ManageOpen));
    assert_eq!(
        answer(&app, ModalKind::TableStyle).as_deref(),
        Some("TableStyleCells(ManageCancel)"),
        "the card alone: Escape closes it"
    );
    // A cell style of its own: the row styles cannot be deleted.
    app.table_style_dialog
        .ts_cards
        .manage
        .as_mut()
        .expect("the manage card is open")
        .selected = "Notes".into();
    let _ = app.update_root(Message::TableStyleCells(TsCellMsg::DeleteAsk));
    assert_eq!(
        answer(&app, ModalKind::TableStyle).as_deref(),
        Some("TableStyleCells(DeleteAnswer(false))")
    );
}

/// The first Escape closes the question, the second the dialog.
#[test]
fn escape_closes_the_question_then_the_dialog() {
    let mut app = with_dialog("OPTIONS", ModalKind::Options);
    app.options_dialog.options_restore_confirm = true;
    press_escape(&mut app);
    assert!(app.dialog_open(ModalKind::Options), "the dialog stays");
    assert!(
        !app.options_dialog.options_restore_confirm,
        "the question closed"
    );
    press_escape(&mut app);
    assert!(
        !app.dialog_open(ModalKind::Options),
        "the second Escape closes it"
    );
}

/// On the keys and aliases pages of Customize the first Escape takes out a
/// new row that is not finished; the next one closes the window.
#[test]
fn escape_takes_out_an_unfinished_new_row_first() {
    use crate::ui::window::alias_editor::AliasMsg;
    for command in ["ALIASEDIT", "SHORTCUTS"] {
        let mut app = with_dialog(command, ModalKind::Cui);
        if command == "ALIASEDIT" {
            let _ = app.update_root(Message::Alias(AliasMsg::EditorAdd));
        } else {
            app.shortcut_editor.take_action(None, "LINE".into());
        }
        let pending = |app: &OpenCADStudio| {
            app.alias_editor.alias_pending_add || app.shortcut_editor.shortcut_pending_add
        };
        assert!(pending(&app), "{command}");
        // The key is waited for: the keyboard sends Esc to the page.
        if app.shortcut_editor.capturing() {
            let _ = app.update_root(Message::Shortcut(ShortcutMsg::CaptureCancel));
        } else {
            press_escape(&mut app);
        }
        assert!(!pending(&app), "{command}: the row is gone");
        assert!(
            app.dialog_open(ModalKind::Cui),
            "{command}: the window stays"
        );
        press_escape(&mut app);
        assert!(!app.dialog_open(ModalKind::Cui), "{command}: it closes");
    }
}

/// Drafting Settings asks before it drops changes: the first Escape asks, the
/// second drops them. That notice is no question for Escape to close.
#[test]
fn the_second_escape_still_discards_after_the_close_question() {
    let mut app = with_dialog("DSETTINGS", ModalKind::DraftingSettings);
    app.drafting_settings.drafting_settings_close_confirm = true;
    assert_eq!(answer(&app, ModalKind::DraftingSettings), None);
    press_escape(&mut app);
    assert!(!app.dialog_open(ModalKind::DraftingSettings));
}

#[test]
fn the_cancel_built_last_takes_escape() {
    let none = escape_answer(|| ());
    assert!(none.is_none(), "no question: Escape closes the dialog");
    let got = escape_answer(|| {
        on_escape_first(Message::Noop);
        on_escape_first(Message::CloseModal);
    });
    assert_eq!(
        got.map(|m| format!("{m:?}")).as_deref(),
        Some("CloseModal"),
        "a card is built after what it covers"
    );
    // Outside the collection a mark changes nothing and passes its message on.
    assert!(matches!(on_escape_first(Message::Noop), Message::Noop));
}

/// A short form inside a dialog: the name row of the page setups, with its
/// own Cancel. Escape cancels the row; the dialog stays.
#[test]
fn escape_cancels_a_short_form_in_a_dialog() {
    let mut app = with_dialog("PLOT", ModalKind::Plot);
    assert_eq!(answer(&app, ModalKind::Plot), None);
    app.plot_ui.plot_dialog.name_rename = false;
    app.plot_ui.plot_dialog.name_input = Some("Setup1".into());
    assert_eq!(
        answer(&app, ModalKind::Plot).as_deref(),
        Some("Plot(Dlg(NameCancel))")
    );
    press_escape(&mut app);
    assert!(app.dialog_open(ModalKind::Plot), "the dialog stays");
    assert_eq!(answer(&app, ModalKind::Plot), None, "the name row closed");
}

/// PREVIEW shows the sheet at once and goes back to the drawing; the Preview
/// of the Plot dialog goes back to that dialog (#5995).
#[test]
fn a_plot_preview_goes_back_to_where_it_was_opened() {
    use crate::ui::window::plot::{PlotDlgMsg, PlotMsg};
    assert!(crate::command::all_registered_command_names().contains(&"PREVIEW"));
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.plot_ui.plot_dialog.background = false;
    let _ = app.run_command_line("LINE 0,0 100,50");
    let i = app.active_tab;
    app.tabs[i].active_cmd = None;
    let close = |app: &mut OpenCADStudio| {
        let _ = app.update(Message::Plot(PlotMsg::Dlg(PlotDlgMsg::PreviewClose)));
    };
    let _ = app.run_command_line("PREVIEW");
    assert!(app.active_modal == Some(ModalKind::PlotPreview), "{:?}", app.command_line.last_error);
    close(&mut app);
    assert!(app.active_modal.is_none(), "back to the drawing");

    let _ = app.on_plot_dialog_open();
    let _ = app.on_plot_dlg_commit(true);
    assert!(app.active_modal == Some(ModalKind::PlotPreview));
    close(&mut app);
    assert!(app.active_modal == Some(ModalKind::Plot), "back to the dialog");
}
