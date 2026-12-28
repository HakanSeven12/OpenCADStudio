//! REVIEWNOTE: the command's start and the point it hands back.

use crate::app::{Message, OpenCADStudio};
use crate::modules::annotate::review_note::{ReviewNotePointCommand, POINT_PICKED, SIZE};
use crate::ui::window::review_note::ReviewNoteTarget;
use iced::Task;

fn start_reviewnote(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    // One selected note: its conversation.
    let selected: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if let [handle] = selected[..] {
        if app.review_note_insert(i, handle).is_some() {
            app.open_review_note(ReviewNoteTarget::Existing(handle));
            return Some(app.finish_dispatch(command_text));
        }
    }
    let command = ReviewNotePointCommand::new(app.review_note_space_size(i));
    app.command_line
        .push_info(&crate::command::CadCommand::prompt(&command));
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REVIEWNOTE"],
    start_reviewnote
));

/// `REVIEWNOTE_POINT_PICKED x y z`: the note dialog for a new note there.
fn start_reviewnote_point_picked(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let parts: Vec<f64> = command_text[POINT_PICKED.len()..]
        .split_whitespace()
        .filter_map(|s| s.parse::<f64>().ok())
        .collect();
    app.tabs[i].active_cmd = None;
    if let [x, y, z] = parts[..] {
        app.open_review_note(ReviewNoteTarget::New([x, y, z]));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "REVIEWNOTE_POINT_PICKED ",
    start: start_reviewnote_point_picked,
});

/// `REVIEWNOTE_RESOLVED`: the Resolved keyword, which shows or hides the
/// resolved notes.
fn start_reviewnote_resolved(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    app.tabs[i].active_cmd = None;
    let hide = !app.prefs.hide_resolved_review_notes;
    app.set_hide_resolved_review_notes(hide);
    app.command_line.push_info(&if hide {
        crate::tr!("review-note-dialog", "resolved-hidden")
    } else {
        crate::tr!("review-note-dialog", "resolved-shown")
    });
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REVIEWNOTE_RESOLVED"],
    start_reviewnote_resolved
));

/// `REVIEWNOTE_SIZE size`: the Size keyword, which gives every note in this
/// space the marker size typed.
fn start_reviewnote_size(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    app.tabs[i].active_cmd = None;
    let size = command_text[SIZE.len()..]
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|size| size.is_finite() && *size > 0.0);
    if let Some(size) = size {
        let (count, locked) = app.resize_review_notes(i, size);
        app.command_line.push_info(&crate::tr!(
            "review-note-dialog",
            "size-done",
            count = count
        ));
        if locked > 0 {
            app.command_line.push_info(&crate::tr!(
                "review-note-dialog",
                "size-locked",
                count = locked
            ));
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "REVIEWNOTE_SIZE ",
    start: start_reviewnote_size,
});
