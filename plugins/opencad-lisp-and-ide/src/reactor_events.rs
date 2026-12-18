//! Host notifications turned into reactor events. The host says which interactive
//! command a tab runs now; the change from the last one gives `:vlr-commandEnded`
//! and `:vlr-commandWillStart`. A selection change gives `:vlr-pickfirstModified`.
//! The events run on the LISP worker, after any LISP that runs at the time.

use std::sync::Mutex;

use crate::rust_lisp;

/// The interactive command each tab ran at the last notification.
static LAST_COMMAND: Mutex<Vec<(u64, String)>> = Mutex::new(Vec::new());

/// The events for a change from command `before` to `now` (either may be none):
/// the old command ends, then the new one starts. The host does not say how a
/// command ended, so it is always `:vlr-commandEnded`.
pub(crate) fn command_events(
    before: Option<&str>,
    now: Option<&str>,
) -> Vec<(&'static str, String)> {
    if before == now {
        return Vec::new();
    }
    let mut events = Vec::new();
    if let Some(name) = before {
        events.push((":VLR-COMMANDENDED", name.to_string()));
    }
    if let Some(name) = now {
        events.push((":VLR-COMMANDWILLSTART", name.to_string()));
    }
    events
}

/// Records `command` as the one `tab_id` runs now and gives the events of the change.
fn track_command(
    last: &mut Vec<(u64, String)>,
    tab_id: u64,
    command: Option<String>,
) -> Vec<(&'static str, String)> {
    // A command the host reports without a name is still a running command: its events carry "".
    let command = command.map(|c| c.trim().to_ascii_uppercase());
    let before = last
        .iter()
        .position(|(t, _)| *t == tab_id)
        .map(|i| last.swap_remove(i).1);
    if let Some(name) = &command {
        last.push((tab_id, name.clone()));
    }
    command_events(before.as_deref(), command.as_deref())
}

pub fn command_state_changed(tab_id: u64, command: Option<String>) {
    let events = {
        let mut last = LAST_COMMAND.lock().unwrap_or_else(|e| e.into_inner());
        track_command(&mut last, tab_id, command)
    };
    if !lisp_cad::reactors::in_use() {
        return;
    }
    for (event, name) in events {
        rust_lisp::queue_reactor_event(tab_id, event, vec![name]);
    }
}

/// A drawing opened, came to the front or is about to close, for document
/// manager reactors (`vlr-docmanager-reactor`). The Start page is no drawing.
pub fn document_event(tab_id: u64, event: &'static str) {
    if tab_id != 0 && lisp_cad::reactors::in_use() {
        rust_lisp::queue_reactor_event(tab_id, event, Vec::new());
    }
}

pub fn selection_changed(tab_id: u64) {
    if lisp_cad::reactors::in_use() {
        rust_lisp::queue_reactor_event(tab_id, ":VLR-PICKFIRSTMODIFIED", Vec::new());
    }
}

/// Appended (`added`), changed (`modified`) and erased (`deleted`) objects, for
/// object and database reactors. `all` when the host cannot list them.
pub fn document_changed(tab_id: u64, added: Vec<u64>, modified: Vec<u64>, deleted: Vec<u64>, all: bool) {
    if lisp_cad::reactors::in_use() {
        rust_lisp::queue_object_changes(tab_id, added, modified, deleted, all);
    }
}

pub fn tab_closed(tab_id: u64) {
    LAST_COMMAND
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(t, _)| *t != tab_id);
}

#[cfg(test)]
mod tests {
    use super::{command_events, track_command};

    /// A command the host reports without a name still starts and ends; callbacks get "".
    #[test]
    fn a_command_without_a_name_still_gives_events_with_an_empty_name() {
        let mut last = Vec::new();
        assert_eq!(
            track_command(&mut last, 1, Some("  ".to_string())),
            vec![(":VLR-COMMANDWILLSTART", String::new())]
        );
        assert_eq!(
            track_command(&mut last, 1, None),
            vec![(":VLR-COMMANDENDED", String::new())]
        );
        assert!(last.is_empty());
        assert_eq!(
            track_command(&mut last, 1, Some("line".to_string())),
            vec![(":VLR-COMMANDWILLSTART", "LINE".to_string())]
        );
    }

    #[test]
    fn command_changes_give_end_then_start() {
        assert!(command_events(None, None).is_empty());
        assert!(command_events(Some("LINE"), Some("LINE")).is_empty());
        assert_eq!(
            command_events(None, Some("LINE")),
            vec![(":VLR-COMMANDWILLSTART", "LINE".to_string())]
        );
        assert_eq!(
            command_events(Some("LINE"), None),
            vec![(":VLR-COMMANDENDED", "LINE".to_string())]
        );
        assert_eq!(
            command_events(Some("LINE"), Some("MOVE")),
            vec![
                (":VLR-COMMANDENDED", "LINE".to_string()),
                (":VLR-COMMANDWILLSTART", "MOVE".to_string())
            ]
        );
    }
}
