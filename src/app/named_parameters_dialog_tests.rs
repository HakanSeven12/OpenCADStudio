//! The Named Parameters dialog: what Apply, Save and Cancel change.

use super::{ModalKind, OpenCADStudio};
use crate::ui::message::Message;
use crate::ui::window::named_parameters::{NamedParametersMsg, ParamField};

/// A drawing with `width = 10` and `height = width / 2`, the dialog open on it.
fn dialog() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.create_parameter(i, "width", "10");
    app.create_parameter(i, "height", "width / 2");
    send(&mut app, NamedParametersMsg::Open);
    assert_eq!(app.active_modal, Some(ModalKind::NamedParameters));
    app
}

fn send(app: &mut OpenCADStudio, msg: NamedParametersMsg) {
    let _ = app.update(Message::NamedParameters(msg));
}

fn type_in(app: &mut OpenCADStudio, idx: usize, field: ParamField, value: &str) {
    send(
        app,
        NamedParametersMsg::Input {
            idx,
            field,
            value: value.to_string(),
        },
    );
}

/// Each parameter of the drawing, as `name = formula`.
fn parameters(app: &OpenCADStudio) -> Vec<String> {
    app.tabs[app.active_tab]
        .scene
        .named_parameters()
        .iter()
        .map(|p| format!("{} = {}", p.name, p.source))
        .collect()
}

#[test]
fn apply_with_a_wrong_formula_keeps_the_parameter() {
    let mut app = dialog();
    type_in(&mut app, 0, ParamField::Formula, "10 +");
    send(&mut app, NamedParametersMsg::Apply);
    assert_eq!(parameters(&app), ["width = 10", "height = width / 2"]);
}

#[test]
fn apply_with_a_wrong_row_changes_no_other_row() {
    for (idx, field, wrong) in [
        (0, ParamField::Formula, "10 +"),
        (0, ParamField::Formula, "height"),
        (0, ParamField::Formula, "missing"),
        (0, ParamField::Name, "height"),
        (0, ParamField::Name, "two words"),
        // The formula is still there, so this row is not a blank one.
        (0, ParamField::Name, ""),
    ] {
        let mut app = dialog();
        send(&mut app, NamedParametersMsg::Add);
        type_in(&mut app, 2, ParamField::Name, "depth");
        type_in(&mut app, 2, ParamField::Formula, "3");
        type_in(&mut app, idx, field, wrong);
        send(&mut app, NamedParametersMsg::Apply);
        assert_eq!(
            parameters(&app),
            ["width = 10", "height = width / 2"],
            "{field:?} {wrong:?}"
        );
        assert!(
            app.named_parameter_editor_error.is_some(),
            "{field:?} {wrong:?}"
        );
        assert!(app.command_line.last_error.is_some(), "{field:?} {wrong:?}");
    }
}

#[test]
fn apply_changes_the_drawing_and_keeps_the_dialog_open() {
    let mut app = dialog();
    type_in(&mut app, 0, ParamField::Formula, "20");
    send(&mut app, NamedParametersMsg::Apply);
    assert_eq!(parameters(&app), ["width = 20", "height = width / 2"]);
    assert_eq!(app.active_modal, Some(ModalKind::NamedParameters));
}

#[test]
fn save_applies_the_rows_and_closes_the_dialog() {
    let mut app = dialog();
    type_in(&mut app, 0, ParamField::Formula, "20");
    // A row that was added and not filled in is no error.
    send(&mut app, NamedParametersMsg::Add);
    send(&mut app, NamedParametersMsg::Save);
    assert_eq!(parameters(&app), ["width = 20", "height = width / 2"]);
    assert_eq!(app.active_modal, None);
}

#[test]
fn save_with_a_wrong_row_changes_nothing_and_keeps_the_dialog_open() {
    let mut app = dialog();
    type_in(&mut app, 0, ParamField::Formula, "10 +");
    type_in(&mut app, 1, ParamField::Formula, "7");
    send(&mut app, NamedParametersMsg::Save);
    assert_eq!(parameters(&app), ["width = 10", "height = width / 2"]);
    assert_eq!(app.active_modal, Some(ModalKind::NamedParameters));
    assert_eq!(app.named_parameter_editor_rows[0].formula, "10 +");

    type_in(&mut app, 0, ParamField::Formula, "20");
    send(&mut app, NamedParametersMsg::Save);
    assert_eq!(parameters(&app), ["width = 20", "height = 7"]);
    assert_eq!(app.active_modal, None);
}

#[test]
fn save_without_an_edit_does_not_modify_the_drawing() {
    let mut app = dialog();
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    send(&mut app, NamedParametersMsg::Save);
    assert_eq!(app.active_modal, None);
    assert!(!app.tabs[i].dirty);
    // The last step is still the one that made `height`.
    app.undo_steps(1);
    assert_eq!(parameters(&app), ["width = 10"]);
}

#[test]
fn a_parameter_that_had_no_value_does_not_stop_the_other_rows() {
    let mut app = dialog();
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .named_parameters_mut()
        .set("open", "missing * 2")
        .unwrap();
    send(&mut app, NamedParametersMsg::Open);
    type_in(&mut app, 0, ParamField::Formula, "20");
    send(&mut app, NamedParametersMsg::Save);
    assert_eq!(
        parameters(&app),
        ["width = 20", "height = width / 2", "open = missing * 2"]
    );
    assert_eq!(app.active_modal, None);
}

#[test]
fn removing_a_parameter_that_another_row_reads_is_refused() {
    let mut app = dialog();
    send(&mut app, NamedParametersMsg::Remove(0));
    send(&mut app, NamedParametersMsg::Save);
    assert_eq!(parameters(&app), ["width = 10", "height = width / 2"]);
    assert_eq!(app.active_modal, Some(ModalKind::NamedParameters));
}

#[test]
fn cancel_closes_the_dialog_and_changes_nothing() {
    let mut app = dialog();
    let i = app.active_tab;
    app.tabs[i].dirty = false;
    type_in(&mut app, 0, ParamField::Formula, "20");
    let _ = app.update(Message::CloseModal);
    assert_eq!(app.active_modal, None);
    assert_eq!(parameters(&app), ["width = 10", "height = width / 2"]);
    assert!(!app.tabs[i].dirty);

    // The next time the dialog opens, it shows the drawing's formula.
    send(&mut app, NamedParametersMsg::Open);
    assert_eq!(app.named_parameter_editor_rows[0].formula, "10");
}
