//! `-GROUP`: the command-line form of GROUP in the prompt order scripts and
//! LISP routines are written against (#5221). The answers come back as
//! `-GROUP [answers…]` (a JSON array); the steps that take objects gather
//! them first and come back with them selected.

use super::*;
use crate::command::{PromptAnswers, PromptFlow, PromptStep, ScriptPromptCommand};

const OPTIONS: [(&str, &str); 8] = [
    ("?", "?"),
    ("Order", "ORDER"),
    ("Add", "ADD"),
    ("Remove", "REMOVE"),
    ("Explode", "EXPLODE"),
    ("REName", "RENAME"),
    ("Selectable", "SELECTABLE"),
    ("Create", "CREATE"),
];

/// What the flow needs to know of the drawing's groups: name, member count
/// and whether it is selectable.
type GroupFacts = Vec<(String, usize, bool)>;

fn run(args: &[&str]) -> Result<PromptStep, PromptStep> {
    Ok(PromptStep::Run(format!("-GROUP {}", serde_json::json!(args))))
}

fn group_flow(groups: GroupFacts) -> PromptFlow {
    Box::new(move |answers| {
        let q = &mut PromptAnswers::new(answers);
        let step = (|| {
            let option = q.keyword(
                crate::t!(
                    "-GROUP  Enter a group option [?/Order/Add/Remove/Explode/REName/Selectable/Create] <Create>:"
                )
                .into_owned(),
                Some("CREATE"),
                &OPTIONS,
            )?;
            let find = |name: &str| {
                groups
                    .iter()
                    .find(|(group, ..)| group.eq_ignore_ascii_case(name))
            };
            let existing = |q: &mut PromptAnswers| -> Result<String, PromptStep> {
                let name = q.text(
                    crate::t!("-GROUP  Enter a group name or [?]:").into_owned(),
                    None,
                )?;
                if name != "?" && find(&name).is_none() {
                    return Err(PromptStep::Retry("No group of that name."));
                }
                Ok(name)
            };
            match option {
                "?" => {
                    let pattern = q.text(
                        crate::t!("-GROUP  Enter group name(s) to list <*>:").into_owned(),
                        Some("*".to_string()),
                    )?;
                    run(&["?", &pattern])
                }
                "CREATE" => {
                    let name = q.text(
                        crate::t!("-GROUP  Enter a group name or [?]:").into_owned(),
                        None,
                    )?;
                    if name == "?" {
                        return run(&["?", "*"]);
                    }
                    if name != "*" && find(&name).is_some() {
                        return Err(PromptStep::Retry("A group of that name exists already."));
                    }
                    let description = q.text(
                        crate::t!("-GROUP  Enter a group description:").into_owned(),
                        Some(String::new()),
                    )?;
                    run(&["CREATE", &name, &description])
                }
                "ADD" | "REMOVE" | "EXPLODE" => {
                    let name = existing(q)?;
                    if name == "?" {
                        return run(&["?", "*"]);
                    }
                    run(&[option, &name])
                }
                "RENAME" => {
                    let old = existing(q)?;
                    if old == "?" {
                        return run(&["?", "*"]);
                    }
                    let new = q.text(
                        crate::t!("-GROUP  Enter a new name for the group or [?]:").into_owned(),
                        None,
                    )?;
                    if new == "?" {
                        return run(&["?", "*"]);
                    }
                    run(&["RENAME", &old, &new])
                }
                "SELECTABLE" => {
                    let name = existing(q)?;
                    if name == "?" {
                        return run(&["?", "*"]);
                    }
                    let selectable = find(&name).is_some_and(|(.., selectable)| *selectable);
                    let flip = q.yes_no(
                        if selectable {
                            crate::t!(
                                "-GROUP  This group is selectable. Make it unselectable? [Yes/No] <Yes>:"
                            )
                        } else {
                            crate::t!(
                                "-GROUP  This group is unselectable. Make it selectable? [Yes/No] <Yes>:"
                            )
                        }
                        .into_owned(),
                        true,
                    )?;
                    let value = if selectable != flip { "1" } else { "0" };
                    run(&["SELECTABLE", &name, value])
                }
                _ => {
                    // ORDER
                    let name = existing(q)?;
                    if name == "?" {
                        return run(&["?", "*"]);
                    }
                    let last = find(&name).map_or(0, |(_, count, _)| count.saturating_sub(1));
                    let from = q.answer(
                        crate::tf!(
                            "-GROUP  Enter position number of the object to reorder (0-{}) or [Reverse order]:",
                            last
                        )
                        .to_string(),
                        None,
                        &[("Reverse order", "R")],
                    )?;
                    if crate::command::keyword_matches("Reverse order", "R", &from) {
                        return run(&["REVERSE", &name]);
                    }
                    let from = position(&from, last)?;
                    let to = q.text(
                        crate::tf!("-GROUP  Replace at position (0-{}) <0>:", last).to_string(),
                        Some("0".to_string()),
                    )?;
                    let to = position(&to, last)?;
                    let count = q.text(
                        crate::t!("-GROUP  Number of objects to re-order <1>:").into_owned(),
                        Some("1".to_string()),
                    )?;
                    let count = count
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .filter(|count| *count >= 1 && from + count <= last + 1)
                        .ok_or(PromptStep::Retry("Invalid input."))?;
                    run(&[
                        "ORDER",
                        &name,
                        &from.to_string(),
                        &to.to_string(),
                        &count.to_string(),
                    ])
                }
            }
        })();
        step.unwrap_or_else(|step| step)
    })
}

/// A member position, 0 to `last`.
fn position(text: &str, last: usize) -> Result<usize, PromptStep> {
    text.trim()
        .parse::<usize>()
        .ok()
        .filter(|at| *at <= last)
        .ok_or(PromptStep::Retry("Invalid input."))
}

/// The objects `-GROUP` hands over once they are gathered: they come back
/// selected, after a `-GROUP` line whose first answer is one of these.
const CREATE_PICKED: &str = "CREATE_PICKED";
const ADD_PICKED: &str = "ADD_PICKED";
const REMOVE_PICKED: &str = "REMOVE_PICKED";

fn start_dash_group(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let rest = command_text
        .split_once(' ')
        .map_or("", |(_, rest)| rest.trim());
    if rest.is_empty() {
        let groups: GroupFacts = app.tabs[i]
            .scene
            .session
            .groups()
            .map(|group| (group.name.clone(), group.entities.len(), group.selectable))
            .collect();
        let command = ScriptPromptCommand::new("-GROUP", group_flow(groups));
        app.command_line.push_info(&command.prompt());
        app.command_line.set_step_options(command.options());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(app.finish_dispatch(command_text));
    }
    let args: Vec<String> = serde_json::from_str(rest).unwrap_or_default();
    let arg = |n: usize| args.get(n).map(String::as_str).unwrap_or("");
    let gather = |app: &mut OpenCADStudio, then: &str, prompt: &'static str| {
        let mut picked = vec![then.to_string()];
        picked.extend(args.iter().skip(1).cloned());
        let pending = format!("-GROUP {}", serde_json::json!(picked));
        app.tabs[i].scene.session.deselect_all();
        let command = crate::modules::draw::select::SelectObjectsCommand::with_prompt(
            "-GROUP", &pending, prompt,
        );
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        Some(app.finish_dispatch(command_text))
    };
    match arg(0) {
        "?" => {
            let pattern = if arg(1).is_empty() { "*" } else { arg(1) };
            let mut rows: Vec<String> = app.tabs[i]
                .scene
                .session
                .groups()
                .filter(|group| crate::io::xref_model::wildcard_match(&group.name, pattern))
                .map(|group| {
                    let mut row = group.name.clone();
                    if !group.description.is_empty() {
                        row.push_str(&format!("  {}", group.description));
                    }
                    row
                })
                .collect();
            rows.sort();
            if rows.is_empty() {
                app.command_line
                    .push_info(crate::t!("GROUP: no groups in this drawing.").as_ref());
            } else {
                app.command_line.push_output(&rows.join("\n"));
            }
            Some(app.finish_dispatch(command_text))
        }
        "CREATE" => gather(app, CREATE_PICKED, "Select objects:"),
        "ADD" => gather(app, ADD_PICKED, "Select objects:"),
        "REMOVE" => gather(app, REMOVE_PICKED, "Remove objects:"),
        CREATE_PICKED => {
            let handles: Vec<_> = app.tabs[i]
                .scene
                .selected_entities()
                .into_iter()
                .map(|(handle, _)| handle)
                .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
                .collect();
            app.tabs[i].scene.session.deselect_all();
            if handles.is_empty() {
                return Some(app.finish_dispatch(command_text));
            }
            let unnamed = arg(1) == "*" || arg(1).is_empty();
            let name = if unnamed {
                super::super::helpers::next_group_auto_name(&app.tabs[i].scene)
            } else {
                arg(1).to_string()
            };
            let undo = app.begin_group_undo(i, "GROUP");
            let group = app.tabs[i].scene.create_group(name.clone(), handles);
            let description = arg(2).to_string();
            if let Some(document::objects::ObjectType::Group(group)) =
                app.tabs[i].scene.session.document.objects.get_mut(&group)
            {
                group.description = description;
                group.unnamed = unnamed;
            }
            app.tabs[i].dirty = true;
            app.commit_group_undo(i, undo);
            Some(app.finish_dispatch(command_text))
        }
        ADD_PICKED | REMOVE_PICKED => {
            let adding = arg(0) == ADD_PICKED;
            let name = arg(1).to_string();
            let handles: Vec<_> = app.tabs[i]
                .scene
                .selected_entities()
                .into_iter()
                .map(|(handle, _)| handle)
                .collect();
            app.tabs[i].scene.session.deselect_all();
            if handles.is_empty() {
                return Some(app.finish_dispatch(command_text));
            }
            let undo = app.begin_group_undo(i, if adding { "GROUP ADD" } else { "GROUP REMOVE" });
            for handle in handles {
                if adding {
                    app.tabs[i].scene.add_entity_to_group_named(&name, handle);
                } else {
                    app.tabs[i].scene.remove_entity_from_group_named(&name, handle);
                }
            }
            app.tabs[i].dirty = true;
            app.commit_group_undo(i, undo);
            Some(app.finish_dispatch(command_text))
        }
        "EXPLODE" => {
            let undo = app.begin_group_undo(i, "UNGROUP");
            app.tabs[i].scene.delete_group_named(arg(1));
            app.tabs[i].dirty = true;
            app.commit_group_undo(i, undo);
            Some(app.finish_dispatch(command_text))
        }
        "RENAME" => {
            let (old, new) = (arg(1), arg(2));
            if app.tabs[i]
                .scene
                .session
                .groups()
                .any(|group| group.name.eq_ignore_ascii_case(new))
            {
                app.command_line.push_error(
                    crate::tf!("GROUP: a group named '{new}' already exists.").as_ref(),
                );
                return Some(app.finish_dispatch(command_text));
            }
            let undo = app.begin_group_undo(i, "GROUP RENAME");
            app.tabs[i].scene.session.rename_group_named(old, new);
            app.tabs[i].dirty = true;
            app.commit_group_undo(i, undo);
            Some(app.finish_dispatch(command_text))
        }
        "SELECTABLE" | "ORDER" | "REVERSE" => {
            let name = arg(1).to_string();
            let numbers: Vec<usize> = args.iter().skip(2).filter_map(|n| n.parse().ok()).collect();
            let undo = app.begin_group_undo(i, "GROUP");
            app.edit_group_named(i, &name, |group| match args[0].as_str() {
                "SELECTABLE" => group.selectable = numbers.first() == Some(&1),
                "REVERSE" => group.entities.reverse(),
                _ => {
                    if let [from, to, count] = numbers[..] {
                        if from + count <= group.entities.len() {
                            let moved: Vec<_> = group.entities.drain(from..from + count).collect();
                            let at = to.min(group.entities.len());
                            group.entities.splice(at..at, moved);
                        }
                    }
                }
            });
            app.tabs[i].dirty = true;
            app.commit_group_undo(i, undo);
            Some(app.finish_dispatch(command_text))
        }
        _ => Some(app.finish_dispatch(command_text)),
    }
}

impl OpenCADStudio {
    /// Change the group called `name` in place, in the undo step that is
    /// being recorded.
    fn edit_group_named(
        &mut self,
        i: usize,
        name: &str,
        edit: impl FnOnce(&mut document::objects::Group),
    ) {
        let scene = &mut self.tabs[i].scene;
        let Some(handle) = scene
            .session
            .groups()
            .find(|group| group.name.eq_ignore_ascii_case(name))
            .map(|group| group.handle)
        else {
            return;
        };
        if scene.session.is_recording_undo() {
            let before = scene.session.document.objects.get(&handle).cloned();
            scene.session.record_undo_object_before(handle, before);
        }
        if let Some(document::objects::ObjectType::Group(group)) =
            scene.session.document.objects.get_mut(&handle)
        {
            edit(group);
        }
        scene.bump_groups_epoch();
    }
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["-GROUP"], start_dash_group));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-GROUP ",
    start: start_dash_group,
});
