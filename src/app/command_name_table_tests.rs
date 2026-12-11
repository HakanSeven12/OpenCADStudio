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

/// The command-name list holds the commands that a user starts by typing
/// their names, also those that only a start registration names, and no
/// step that another command or a button sends.
#[test]
fn the_command_names_are_the_typed_start_names() {
    let names = commands::command_names();
    for name in [
        "VPMAX",
        "-VPORTS",
        "-FIELD",
        "-PAGESETUP",
        "CLEANSCREENON",
        "ADDVERTEX",
        "ZOOM",
    ] {
        assert!(names.contains(&name), "{name} is not in the list");
    }
    // A registration of more words is a command and its option.
    for name in [
        "_ATTDEF_PICKED",
        "BLOCK_OBJECTS_GATHERED",
        "_CENTERRESET_APPLY",
        "PUBLISHNEXT",
        "ZOOM EXTENTS",
    ] {
        assert!(!names.contains(&name), "{name} is in the list");
    }
    let starts = inventory::iter::<crate::command::CommandStart>
        .into_iter()
        .map(|start| (start.names, start.internal))
        .chain(
            inventory::iter::<commands::AppCommandStart>
                .into_iter()
                .map(|start| (start.names, start.internal)),
        );
    let mut wrong = Vec::new();
    let mut steps = Vec::new();
    for (start_names, internal) in starts {
        for name in start_names.iter().filter(|name| !name.contains(' ')) {
            if names.contains(name) == internal {
                wrong.push(*name);
            }
            // Dispatch takes a typed `_` off a name it does not know, so a
            // start name that begins with `_` is a step, never a typed command.
            if name.starts_with('_') && !internal {
                steps.push(*name);
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "listed and internal, or neither: {wrong:?}"
    );
    assert!(steps.is_empty(), "steps not marked internal: {steps:?}");
}

/// Autocomplete offers a command that only a start registration names, and
/// no internal step.
#[test]
fn autocomplete_offers_the_typed_commands_and_no_internal_step() {
    let mut app = OpenCADStudio::new_for_test();
    for (typed, offered) in [
        ("VPMA", "VPMAX"),
        ("-VPOR", "-VPORTS"),
        ("CLEANSCREENO", "CLEANSCREENON"),
    ] {
        app.command_line.input = typed.to_string();
        let matches = app.command_line.autocomplete_matches();
        assert!(
            matches.iter().any(|name| name == offered),
            "{typed}: {matches:?}"
        );
    }
    for typed in ["_ATTDEF", "BLOCK_OBJECTS", "_CENTERRESET"] {
        app.command_line.input = typed.to_string();
        let matches = app.command_line.autocomplete_matches();
        assert!(matches.is_empty(), "{typed}: {matches:?}");
    }
}

/// The automation `commands` request describes a command that only a start
/// registration names, and refuses an internal step.
#[test]
fn the_commands_request_knows_the_typed_commands_only() {
    let mut app = OpenCADStudio::new_for_test();
    let found = app
        .control_request(serde_json::json!({"op":"commands","name":"vpmax"}))
        .0;
    assert_eq!(found["command"]["name"], "VPMAX", "{found}");
    let refused = app
        .control_request(serde_json::json!({"op":"commands","name":"_ATTDEF_PICKED"}))
        .0;
    assert_eq!(refused["code"], "unknown_command", "{refused}");
}

/// A setting or a Block Editor command typed while a command runs is
/// answered by its transparent family and leaves the command running.
#[test]
fn a_transparent_family_leaves_the_running_command_running() {
    for name in [
        "BACTIONBARMODE",
        "CANNOSCALE",
        "BGRIPSET",
        "_BGRIPSET",
        "BCONSTRUCTION SHOW",
        "BCYCLEORDER",
    ] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.dispatch_command("LINE");
        let start = app.command_line.history.len();
        let _ = app.dispatch_command(name);
        let running = app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .map(|command| command.name().to_string());
        assert_eq!(running.as_deref(), Some("LINE"), "{name}");
        assert!(
            !app.command_line.history[start..]
                .iter()
                .any(|line| line.text.contains("Unknown command")),
            "{name}"
        );
    }
}
