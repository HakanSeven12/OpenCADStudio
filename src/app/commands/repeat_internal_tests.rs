//! The lines the application builds for itself (the palette's, Quick
//! Select's and FILTER's NAMEDSEL forms) stay out of Repeat, the recall and
//! the command Enter repeats.

use crate::app::{Message, OpenCADStudio};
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

fn hex(handles: &[Handle]) -> String {
    handles
        .iter()
        .map(|handle| format!("{:X}", handle.value()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Repeat's list, the recall and the command Enter repeats.
fn records(app: &OpenCADStudio) -> (Vec<String>, Vec<String>, Option<String>) {
    (
        app.command_line.recent_commands.clone(),
        app.command_line.cmd_recall.clone(),
        app.tabs[app.active_tab].last_cmd.clone(),
    )
}

/// LINE typed and ended with Esc: the three records hold LINE.
fn after_a_typed_line(app: &mut OpenCADStudio) {
    let _ = app.run_command_line("LINE");
    let _ = app.update(Message::CommandLine(
        crate::ui::command_line::CommandLineMsg::Escape,
    ));
    let (recent, recall, last) = records(app);
    assert_eq!(recent.last().map(String::as_str), Some("LINE"));
    assert_eq!(recall.last().map(String::as_str), Some("LINE"));
    assert_eq!(last.as_deref(), Some("LINE"));
}

#[test]
fn an_unrecorded_line_leaves_repeat_recall_and_enter_alone() {
    let mut app = new_app();
    let lines = add_lines(&mut app, 2);
    after_a_typed_line(&mut app);
    let before = records(&app);
    let _ = app.dispatch_unrecorded(&format!("NAMEDSEL SAVE A {}", hex(&lines)));
    assert!(app.tabs[app.active_tab]
        .scene
        .named_selection("A")
        .is_some());
    assert_eq!(records(&app), before);
}

#[test]
fn a_typed_namedsel_line_is_recorded() {
    let mut app = new_app();
    let lines = add_lines(&mut app, 2);
    let line = format!("NAMEDSEL SAVE A {}", hex(&lines));
    let _ = app.dispatch_command(&line);
    assert_eq!(app.command_line.recent_commands.last(), Some(&line));
}

#[test]
fn the_next_command_is_recorded_after_an_unrecorded_line_that_fails() {
    let mut app = new_app();
    let lines = add_lines(&mut app, 1);
    let _ = app.dispatch_unrecorded(&format!("NAMEDSEL ADD GHOST {}", hex(&lines)));
    let _ = app.dispatch_command("REGEN");
    assert_eq!(
        app.command_line.recent_commands.last().map(String::as_str),
        Some("REGEN")
    );
}

#[test]
fn namedsel_typed_by_the_user_stays_in_repeat_and_its_follow_up_does_not() {
    use crate::command::StepInput;
    let mut app = new_app();
    let lines = add_lines(&mut app, 2);
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(lines[0], true);
    app.tabs[i].scene.select_entity(lines[1], false);
    let _ = app.run_command_line("NAMEDSEL");
    let _ = app.feed_command(StepInput::Text("SAVE".into()));
    let _ = app.feed_command(StepInput::Text("A".into()));
    assert!(
        app.tabs[i].scene.named_selection("A").is_some(),
        "the set is saved"
    );
    let (recent, recall, last) = records(&app);
    assert_eq!(recent.last().map(String::as_str), Some("NAMEDSEL"));
    assert_eq!(recall.last().map(String::as_str), Some("NAMEDSEL"));
    // Bare NAMEDSEL does not set the command Enter repeats (it starts its
    // command without `finish_dispatch`); its follow-up must not set it either.
    assert!(
        !recent
            .iter()
            .chain(recall.iter())
            .chain(last.iter())
            .any(|line| line.starts_with("NAMEDSEL SAVE")),
        "{recent:?} {recall:?} {last:?}"
    );
}

fn palette(app: &mut OpenCADStudio, msg: crate::ui::window::named_selections::NamedSelectionsMsg) {
    let _ = app.update(Message::NamedSelections(msg));
}

fn pick(app: &mut OpenCADStudio, name: &str) {
    use crate::ui::window::named_selections::NamedSelectionsMsg as Msg;
    palette(
        app,
        Msg::Pick {
            name: name.to_string(),
            add: false,
        },
    );
}

fn select_only(app: &mut OpenCADStudio, handle: Handle) {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(handle, true);
}

fn members(app: &OpenCADStudio, name: &str) -> Option<Vec<Handle>> {
    app.tabs[app.active_tab]
        .scene
        .named_selection(name)
        .map(|(_, members)| members)
}

/// Three lines; the palette is open; LINE typed and ended.
fn palette_open() -> (OpenCADStudio, Vec<Handle>) {
    let mut app = new_app();
    let lines = add_lines(&mut app, 3);
    let _ = app.dispatch_command("NAMEDSELOPEN");
    after_a_typed_line(&mut app);
    (app, lines)
}

#[test]
fn palette_save_add_remove_rename_and_delete_leave_repeat_alone() {
    use crate::ui::window::named_selections::NamedSelectionsMsg as Msg;
    let (mut app, lines) = palette_open();
    let before = records(&app);
    select_only(&mut app, lines[0]);
    palette(&mut app, Msg::SaveStart);
    palette(&mut app, Msg::SaveName("A".into()));
    palette(&mut app, Msg::SaveSubmit);
    assert_eq!(members(&app, "A"), Some(vec![lines[0]]));
    assert_eq!(records(&app), before, "Save");
    pick(&mut app, "A");
    select_only(&mut app, lines[1]);
    palette(&mut app, Msg::Add);
    assert_eq!(members(&app, "A"), Some(vec![lines[0], lines[1]]));
    assert_eq!(records(&app), before, "Add");
    select_only(&mut app, lines[1]);
    palette(&mut app, Msg::Remove);
    assert_eq!(members(&app, "A"), Some(vec![lines[0]]));
    assert_eq!(records(&app), before, "Remove");
    palette(&mut app, Msg::RenameStart);
    palette(&mut app, Msg::RenameName("B".into()));
    palette(&mut app, Msg::RenameSubmit);
    assert!(members(&app, "A").is_none() && members(&app, "B").is_some());
    assert_eq!(records(&app), before, "Rename");
    palette(&mut app, Msg::Delete);
    assert!(members(&app, "B").is_none());
    assert_eq!(records(&app), before, "Delete");
}

#[test]
fn a_palette_add_with_nothing_selected_records_nothing() {
    use crate::command::StepInput;
    use crate::ui::window::named_selections::NamedSelectionsMsg as Msg;
    let (mut app, lines) = palette_open();
    let _ = app.dispatch_unrecorded(&format!("NAMEDSEL SAVE A {}", hex(&lines[..1])));
    let before = records(&app);
    pick(&mut app, "A");
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    palette(&mut app, Msg::Add);
    assert!(
        app.tabs[i].active_cmd.is_some(),
        "Add starts at Select objects:"
    );
    let _ = app.feed_command(StepInput::SelectionComplete(vec![lines[2]]));
    assert!(app.tabs[i].active_cmd.is_none());
    assert_eq!(members(&app, "A"), Some(vec![lines[0], lines[2]]));
    // The command Enter repeats is in the records: still LINE, not the gather.
    assert_eq!(records(&app), before);
}

#[test]
fn quick_select_and_filter_into_a_set_leave_repeat_alone() {
    use crate::app::{QSelectResult, QSelectTarget};
    use crate::ui::messages::{FilterMsg, QSelectMsg};
    let (mut app, lines) = palette_open();
    let before = records(&app);
    let qselect = |app: &mut OpenCADStudio, msg| {
        let _ = app.update(Message::QSelect(msg));
    };
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    qselect(&mut app, QSelectMsg::SetTarget(QSelectTarget::Set));
    qselect(&mut app, QSelectMsg::SetSetName("Q".into()));
    qselect(&mut app, QSelectMsg::Apply);
    assert_eq!(members(&app, "Q"), Some(lines.clone()));
    assert_eq!(records(&app), before, "Quick Select");
    qselect(&mut app, QSelectMsg::Open);
    qselect(&mut app, QSelectMsg::SetType(Some("Line".into())));
    qselect(&mut app, QSelectMsg::Advanced);
    let filter = |app: &mut OpenCADStudio, msg| {
        let _ = app.update(Message::FilterDialog(msg));
    };
    filter(&mut app, FilterMsg::Target(QSelectTarget::Set));
    filter(&mut app, FilterMsg::SetName("F".into()));
    filter(&mut app, FilterMsg::Result(QSelectResult::New));
    filter(&mut app, FilterMsg::Apply);
    assert_eq!(members(&app, "F"), Some(lines));
    assert_eq!(records(&app), before, "FILTER");
}

#[test]
fn palette_hide_isolate_and_unisolate_are_recorded() {
    use crate::ui::window::named_selections::NamedSelectionsMsg as Msg;
    let (mut app, lines) = palette_open();
    let _ = app.dispatch_unrecorded(&format!("NAMEDSEL SAVE A {}", hex(&lines[..1])));
    pick(&mut app, "A");
    let last = |app: &OpenCADStudio| {
        let (recent, recall, _) = records(app);
        (recent.last().cloned(), recall.last().cloned())
    };
    palette(&mut app, Msg::Hide);
    let hide = Some("HIDEOBJECTS".to_string());
    assert_eq!(last(&app), (hide.clone(), hide));
    palette(&mut app, Msg::Unhide);
    palette(&mut app, Msg::Isolate);
    let isolate = Some("ISOLATEOBJECTS".to_string());
    assert_eq!(last(&app), (isolate.clone(), isolate));
    palette(&mut app, Msg::Unisolate);
    let unisolate = Some("UNISOLATEOBJECTS".to_string());
    assert_eq!(last(&app), (unisolate.clone(), unisolate));
}
