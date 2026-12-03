//! Every command name registered to start by its name alone
//! (`CommandStart`, `AppCommandStart`) runs on a new drawing: it is never
//! answered "Unknown command", Escape ends what it starts, and it leaves
//! the undo history as a command must.

use super::*;
use crate::ui::command_line::CommandLineMsg;

/// The names, each once, in order.
fn registered_names() -> Vec<&'static str> {
    let commands = inventory::iter::<crate::command::CommandStart>
        .into_iter()
        .flat_map(|start| start.names.iter().copied());
    let app_commands = inventory::iter::<commands::AppCommandStart>
        .into_iter()
        .flat_map(|start| start.names.iter().copied());
    let mut names: Vec<&'static str> = commands.chain(app_commands).collect();
    names.sort_unstable();
    names.dedup();
    names
}

fn undo_steps(app: &OpenCADStudio) -> usize {
    let tab = app.active_tab;
    app.tabs[tab].history.undo_stack.step_labels(None).len()
}

/// A command can take more than one Escape to end: Escape at a prompt
/// inside a command first goes back to the command's main prompt (the
/// direction modes of CREATEPOINTMANUAL, a settings dialog that returns to
/// its command).
const MOST_ESCAPES: usize = 3;

/// What is wrong with `name` on a new drawing, if anything.
fn check(name: &str) -> Vec<String> {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let steps_before = undo_steps(&app);
    let start = app.command_line.history.len();
    let _ = app.dispatch_command(name);
    app.finish_all_pending_history();
    let mut failures = Vec::new();
    if let Some(line) = app.command_line.history[start..]
        .iter()
        .find(|line| line.text.contains("Unknown command"))
    {
        failures.push(format!("{name}: {}", line.text));
    }
    let started = app.tabs[app.active_tab].active_cmd.is_some();
    for _ in 0..MOST_ESCAPES {
        if app.tabs[app.active_tab].active_cmd.is_none() {
            break;
        }
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    }
    app.finish_all_pending_history();
    if app.tabs[app.active_tab].active_cmd.is_some() {
        failures.push(format!("{name}: still runs after {MOST_ESCAPES} Escapes"));
    }
    // A command that Escape ended changed nothing; one that ended at
    // once (a setting such as FRAMES0) is one step at most.
    let steps = undo_steps(&app).saturating_sub(steps_before);
    let most = if started { 0 } else { 1 };
    if steps > most {
        let how = if started { "after Escape" } else { "at once" };
        failures.push(format!("{name}: {steps} undo steps {how}"));
    }
    failures
}

#[test]
fn every_registered_name_starts_and_escape_ends_it() {
    // HELP, DONATE, REPORT and others open a web page.
    const { assert!(!crate::sys::OPENS_EXTERNALLY) };
    let names = registered_names();
    assert!(
        names.len() > 700,
        "the registries were read: {} names",
        names.len()
    );
    let failures: Vec<String> = names.iter().flat_map(|name| check(name)).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The ATTMODE commands set the attribute display as `ATTDISP` does.
#[test]
fn attmode_commands_set_the_attribute_display() {
    for (name, mode) in [("ATTMODE0", 0), ("ATTMODE1", 1), ("ATTMODE2", 2)] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let tab = app.active_tab;
        let other = (mode + 1) % 3;
        app.tabs[tab]
            .scene
            .session
            .document
            .header
            .attribute_visibility = other;
        let _ = app.dispatch_command(name);
        let shown = app.tabs[tab]
            .scene
            .session
            .document
            .header
            .attribute_visibility;
        assert_eq!(shown, mode, "{name}");
    }
}

/// Outside the Block Editor, a visibility command says why once.
#[test]
fn a_visibility_command_outside_the_block_editor_says_why_once() {
    for name in ["BVHIDE", "BVSTATE", "_BVSHOW"] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let start = app.command_line.history.len();
        let _ = app.dispatch_command(name);
        let said: Vec<&str> = app.command_line.history[start..]
            .iter()
            .map(|line| line.text.as_str())
            .collect();
        assert_eq!(said.len(), 1, "{name}: {said:?}");
        assert!(said[0].contains("Block Editor"), "{name}: {said:?}");
    }
}
