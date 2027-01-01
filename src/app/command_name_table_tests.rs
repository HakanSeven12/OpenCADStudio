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

/// In parts, which run at the same time: each name gets an application.
#[rstest::rstest]
fn every_registered_name_starts_and_escape_ends_it(#[values(0, 1, 2, 3, 4, 5, 6, 7)] part: usize) {
    // HELP, DONATE, REPORT and others open a web page.
    const { assert!(!crate::sys::OPENS_EXTERNALLY) };
    let names = registered_names();
    assert!(
        names.len() > 700,
        "the registries were read: {} names",
        names.len()
    );
    let failures: Vec<String> = names.iter().skip(part).step_by(8).flat_map(|name| check(name)).collect();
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

/// A command with a help page is in the Command List of `main.cui`, under
/// one of its names: a command added to the program alone cannot be put on
/// a toolbar or found by the command search. A new one goes in `main.cui`.
#[test]
fn every_command_with_a_help_page_is_in_the_command_list() {
    // Second names whose command starts from a registration of its own.
    const SECOND_NAMES: &[&str] = &["ATTEXT", "IM"];
    let listed: std::collections::HashSet<String> = crate::ui::cui::main_cui()
        .commands
        .iter()
        .filter_map(|c| crate::ui::cui::xml::macro_command(&c.macro_))
        .filter_map(|verb| {
            let verb = verb.trim_start_matches('\'').trim_start_matches('-');
            verb.split(' ').next().map(str::to_string)
        })
        .collect();
    let aliases = crate::command::aliases::default_map();
    let same_start = |name: &str| -> Vec<&'static str> {
        inventory::iter::<crate::command::CommandStart>
            .into_iter()
            .map(|start| start.names)
            .chain(
                inventory::iter::<commands::AppCommandStart>
                    .into_iter()
                    .map(|start| start.names),
            )
            .filter(|names| names.contains(&name))
            .flatten()
            .copied()
            .collect()
    };
    let missing: Vec<&str> = commands::command_names()
        .iter()
        .copied()
        .filter(|name| !name.starts_with('-') && !SECOND_NAMES.contains(name))
        .filter(|name| !crate::modules::registry::is_system_variable(name))
        .filter(|name| crate::command::command_summary(name).is_some())
        .filter(|name| {
            !listed.contains(*name)
                && !aliases.get(*name).is_some_and(|to| listed.contains(to))
                && !same_start(name).iter().any(|other| listed.contains(*other))
        })
        .collect();
    assert!(missing.is_empty(), "not in the Command List: {missing:?}");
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

/// A line typed at the command line and ended with Enter.
fn type_line(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

/// Whether the command line answered "Unknown command" after `start`.
fn refused_since(app: &OpenCADStudio, start: usize) -> bool {
    app.command_line.history[start..]
        .iter()
        .any(|line| line.text.contains("Unknown command"))
}

/// A typed line names an internal step by its name, by the name with the
/// prefixes dispatch takes off, or through an alias; a command does not.
#[test]
fn a_typed_line_names_an_internal_step() {
    let mut app = OpenCADStudio::new_for_test();
    let mut aliases = app.command_aliases.clone();
    aliases.insert("UA".into(), "UNIONAPPLY".into());
    app.set_command_aliases(aliases);
    for line in [
        "_ATTDEF_PICKED",
        "_attdef_picked A 1",
        "'_SELECT_DONE",
        "_UNIONAPPLY",
        "._UNIONAPPLY",
        "UA",
    ] {
        assert!(app.typed_internal_step(line).is_some(), "{line}");
    }
    for line in ["LINE", "BVHIDE", "ZOOM EXTENTS", "_LINE", "L", ""] {
        assert!(app.typed_internal_step(line).is_none(), "{line}");
    }
}

/// The command line refuses an internal step as an unknown command, with or
/// without words after it, and starts nothing.
#[test]
fn the_command_line_refuses_an_internal_step() {
    for line in [
        "_SELECT_DONE",
        "BLOCK_OBJECTS_GATHERED",
        "_ATTDEF_PICKED A 1",
    ] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let start = app.command_line.history.len();
        type_line(&mut app, line);
        assert!(refused_since(&app, start), "{line}");
        assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{line}");
    }
}

/// The command or button that sends a step still starts it.
#[test]
fn a_sent_internal_step_still_starts() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let start = app.command_line.history.len();
    let _ = app.dispatch_command("BLOCK_OBJECTS_GATHERED");
    assert!(!refused_since(&app, start));
    let _ = app.dispatch_ribbon_command("_SELECT_DONE");
    assert!(!refused_since(&app, start));
}

/// A script that names an internal step does not run, from SCRIPT, from an
/// unattended run, from the startup `--script` or from a plugin.
#[test]
fn a_script_that_names_an_internal_step_does_not_run() {
    let script = "CIRCLE\n0,0\n5\nUNIONAPPLY\n";
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let start = app.command_line.history.len();
    let _ = app.run_script("refused.scr", script);
    assert!(refused_since(&app, start));
    assert!(app.scripts.script_queue.is_empty());
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut app = OpenCADStudio::new_for_test();
        assert_eq!(app.run_batch(script, &[]), 1);
        let entities = app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .count();
        assert_eq!(entities, 0, "the CIRCLE row ran");
        for has_files in [false, true] {
            let mut app = OpenCADStudio::new_for_test();
            let start = app.command_line.history.len();
            let lines: Vec<String> = script.lines().map(str::to_string).collect();
            let _ = app.startup_script(lines, has_files);
            assert!(refused_since(&app, start), "has_files {has_files}");
            assert!(app.scripts.script_queue.is_empty(), "has_files {has_files}");
            assert!(app.pending.pending_startup_script_lines.is_empty());
        }
    }
    let app = OpenCADStudio::new_for_test();
    let refused = app.check_script_command_allowed("_ATTDEF_PICKED");
    assert!(
        refused
            .as_ref()
            .is_err_and(|err| err.contains("Unknown command")),
        "{refused:?}"
    );
    assert!(app.check_script_command_allowed("CIRCLE 0,0 5").is_ok());
}

/// The automation requests that start a command refuse an internal step.
#[test]
fn automation_refuses_an_internal_step() {
    for request in [
        serde_json::json!({"op":"run","cmd":"_ATTDEF_PICKED"}),
        serde_json::json!({"op":"run","cmd":"_ATTDEF_PICKED","chain":false}),
        serde_json::json!({"op":"start","cmd":"BLOCK_OBJECTS_GATHERED"}),
        serde_json::json!({"op":"command","name":"_SELECT_DONE"}),
        serde_json::json!({"op":"script_run","lines":["CIRCLE","0,0","5","UNIONAPPLY"]}),
    ] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let state = app.control_state();
        let mut request = request;
        request["protocol"] = serde_json::json!(1);
        request["request_id"] = serde_json::json!("refuse");
        request["client_id"] = serde_json::json!("command-name-tests");
        request["document_id"] = state["document_id"].clone();
        request["revision"] = state["revision"].clone();
        let refused = app.automation_op(&request.to_string());
        assert_eq!(refused["code"], "unknown_command", "{request}: {refused}");
        let entities = app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .count();
        assert_eq!(entities, 0, "{request}: a row ran");
    }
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

/// The annotation scaling commands start from their registrations, as other
/// commands do: they end a running command, go on the Repeat list, and are
/// refused with no drawing open. The steps they send are internal.
#[test]
fn the_annotation_scaling_commands_start_as_commands() {
    for (line, started) in [
        ("ANNORESET", "ANNORESET"),
        ("ANNOUPDATE", "ANNOUPDATE"),
        ("OBJECTSCALE", "OBJECTSCALE"),
        ("AIOBJECTSCALEADD", "AIOBJECTSCALEADD"),
        ("AIOBJECTSCALEREMOVE", "AIOBJECTSCALEREMOVE"),
        ("OBJECTSCALE add", "AIOBJECTSCALEADD"),
        ("OBJECTSCALE DELETE", "AIOBJECTSCALEREMOVE"),
        ("-OBJECTSCALE", "-OBJECTSCALE"),
        ("-SCALELISTEDIT", "-SCALELISTEDIT"),
    ] {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let _ = app.dispatch_command("LINE");
        let _ = app.dispatch_command(line);
        let running = app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .map(|command| command.name().to_string());
        assert_eq!(running.as_deref(), Some(started), "{line}");
        assert!(
            app.command_line
                .recent_commands
                .iter()
                .any(|recent| recent == line),
            "{line}: {:?}",
            app.command_line.recent_commands
        );

        let mut start_tab = OpenCADStudio::new_for_test();
        assert!(start_tab.tabs[start_tab.active_tab].is_start, "{line}");
        let _ = start_tab.dispatch_command(line);
        assert!(
            start_tab.tabs[start_tab.active_tab].active_cmd.is_none(),
            "{line} started on the Start tab"
        );
    }
    let internal = |name: &str| {
        inventory::iter::<commands::AppCommandStart>
            .into_iter()
            .find(|start| start.names.contains(&name))
            .map(|start| start.internal)
    };
    for step in [
        "_ANNOSCALEADD_APPLY",
        "_ANNOSCALEREMOVE_APPLY",
        "_ANNOSCALEDLG_APPLY",
        "_ANNORESET_APPLY",
        "_ANNOUPDATE_APPLY",
    ] {
        assert_eq!(internal(step), Some(true), "{step}");
    }
}

/// Each name has one start registration. With two, the one that runs
/// depends on the order of the registrations, which can change from one
/// build to the next.
#[test]
fn each_start_name_is_registered_once() {
    let mut count = std::collections::BTreeMap::<&str, usize>::new();
    let names = inventory::iter::<crate::command::CommandStart>
        .into_iter()
        .flat_map(|start| start.names.iter())
        .chain(
            inventory::iter::<commands::AppCommandStart>
                .into_iter()
                .flat_map(|start| start.names.iter()),
        );
    for name in names {
        *count.entry(name).or_default() += 1;
    }
    let twice: Vec<&str> = count
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(name, _)| name)
        .collect();
    assert!(twice.is_empty(), "registered more than once: {twice:?}");
}
