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

pub fn command_state_changed(tab_id: u64, command: Option<String>) {
    let command = command
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| !c.is_empty());
    let before = {
        let mut last = LAST_COMMAND.lock().unwrap_or_else(|e| e.into_inner());
        let before = last
            .iter()
            .position(|(t, _)| *t == tab_id)
            .map(|i| last.swap_remove(i).1);
        if let Some(name) = &command {
            last.push((tab_id, name.clone()));
        }
        before
    };
    if !lisp_cad::reactors::in_use() {
        return;
    }
    for (event, name) in command_events(before.as_deref(), command.as_deref()) {
        rust_lisp::queue_reactor_event(tab_id, event, vec![name]);
    }
}

pub fn selection_changed(tab_id: u64) {
    if lisp_cad::reactors::in_use() {
        rust_lisp::queue_reactor_event(tab_id, ":VLR-PICKFIRSTMODIFIED", Vec::new());
    }
}

/// Changed (`modified`) and erased (`deleted`) objects, for object reactors.
/// `all` when the host cannot list them.
pub fn document_changed(tab_id: u64, modified: Vec<u64>, deleted: Vec<u64>, all: bool) {
    if lisp_cad::reactors::in_use() {
        rust_lisp::queue_object_changes(tab_id, modified, deleted, all);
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
    use super::command_events;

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
