//! A click on the command line before a command keeps its answers there.

use super::*;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::ViewportMsg;

fn line(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    if !app.command_line.input.is_empty() {
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    }
}

/// #5757: the field clicked while idle takes the next command's answers,
/// and only that command's.
#[test]
fn a_command_line_clicked_before_the_command_keeps_its_answers() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.prefs.dyn_input = true;
    line(&mut app, "PLINE");
    line(&mut app, "10,20");
    assert!(app.dyn_capturing(), "dynamic input has the keys");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(app.tabs[app.active_tab].active_cmd.is_none());

    let _ = app.update(Message::CommandLine(CommandLineMsg::Claim));
    line(&mut app, "PLINE");
    line(&mut app, "10,20");
    assert!(!app.dyn_capturing(), "the clicked command line has them");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    line(&mut app, "PLINE");
    line(&mut app, "10,20");
    assert!(app.dyn_capturing(), "the claim ends with its command");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));

    let _ = app.update(Message::CommandLine(CommandLineMsg::Claim));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
    assert!(!app.command_line.claimed, "a click in the drawing gives them back");
}

/// #5758: a file of a type that does not open as a drawing gets one line,
/// not the report of a damaged drawing.
#[test]
fn a_file_of_another_type_is_refused_without_a_recovery_report() {
    use crate::ui::messages::FileOpenMsg;
    let folder = std::env::temp_dir().join(format!("ocs-open-type-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("model.ifc");
    std::fs::write(&path, "ISO-10303-21;\nEND-ISO-10303-21;\n").unwrap();
    let mut app = OpenCADStudio::new_for_test();
    let task = app.update(Message::FileOpen(FileOpenMsg::OpenPathPicked(Some((path, 32)))));
    app.drive_headless_task(task).unwrap();
    assert!(app.file_jobs.opening.is_none());
    assert!(app.file_jobs.recovery_report.is_none());
    assert_ne!(app.active_modal, Some(ModalKind::Recovery));
    let lines = app.command_line.history_plain_text();
    assert!(lines.contains("model.ifc") && lines.contains("XATTACH"), "{lines}");
    let _ = std::fs::remove_dir_all(&folder);
}

/// #6031: the lines above the input can be selected, and one that did not
/// change keeps its selection when another line comes.
#[test]
fn the_lines_above_the_input_are_texts_to_select() {
    use crate::ui::command_line::CommandHistoryMsg;
    use iced::widget::text_editor::{Action, Edit};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.command_line.clear_history();
    app.command_line.push_output("Distance = 12.5");
    let recent = |app: &mut OpenCADStudio, action| {
        let _ = app.update(Message::CommandHistory(CommandHistoryMsg::Recent(0, action)));
    };
    recent(&mut app, Action::Move(iced::advanced::text::editor::Motion::Home));
    assert_eq!(app.command_line_ui.recent_contents.len(), 1);
    recent(&mut app, Action::SelectAll);
    let selected = |app: &OpenCADStudio| app.command_line_ui.recent_contents[0].selection();
    assert_eq!(selected(&app).as_deref(), Some("Distance = 12.5"));
    // They are not for typing in: a word of an input method goes to the input.
    recent(&mut app, Action::Edit(Edit::Insert('x')));
    recent(&mut app, Action::Edit(Edit::Paste(std::sync::Arc::new("LINE".to_string()))));
    assert_eq!(app.command_line_ui.recent_contents[0].text(), "Distance = 12.5");
    assert_eq!(app.command_line.input, "LINE");
    assert_eq!(selected(&app).as_deref(), Some("Distance = 12.5"));
}
